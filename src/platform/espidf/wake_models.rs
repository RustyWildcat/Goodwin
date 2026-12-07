use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
};

use goodwin_error::{Context, Result, ensure};

use crate::{
    model,
    wake_catalog::{CATALOG_LIMIT, Catalog, Model, RELEASES, Runtime, Selection},
    wake_tflite::TfliteModel,
};

use super::{release_download::get, storage::MOUNT};

const RUNTIMES: &[Runtime] = &[Runtime::MicroWakeWord, Runtime::MicroTflite];
const MODEL_LIMIT: u64 = 512 * 1024;

#[repr(align(16))]
struct AlignedModel<const N: usize>([u8; N]);

const MICRO: &[u8; 40448] =
    include_bytes!(concat!(env!("OUT_DIR"), "/goodwin-microwakeword.tflite"));
const LIVEKIT: &[u8; 451032] =
    include_bytes!(concat!(env!("OUT_DIR"), "/goodwin-micro-int8.tflite"));
static MICRO_MODEL: AlignedModel<{ MICRO.len() }> = AlignedModel(*MICRO);
static LIVEKIT_MODEL: AlignedModel<{ LIVEKIT.len() }> = AlignedModel(*LIVEKIT);

fn builtin_asset(selection: &Selection) -> Option<&'static [u8]> {
    match (selection.runtime, selection.sha256.as_str()) {
        (Runtime::MicroWakeWord, model::WAKE_MODEL_SHA) if selection.id == model::WAKE_MODEL_ID => {
            Some(&MICRO_MODEL.0)
        }
        (Runtime::MicroTflite, model::LEGACY_WAKE_MODEL_SHA) => Some(&LIVEKIT_MODEL.0),
        _ => None,
    }
}

pub(super) struct Candidate {
    pub selection: Selection,
    bytes: Option<Vec<u8>>,
}

impl Candidate {
    pub(super) fn builtin() -> Self {
        Self {
            selection: Selection {
                id: model::WAKE_MODEL_ID.into(),
                wake_word: model::WAKE_WORD.into(),
                tier: "micro".into(),
                sha256: model::WAKE_MODEL_SHA.into(),
                runtime: Runtime::MicroWakeWord,
                score_threshold: Some(model::WAKE_THRESHOLD),
            },
            bytes: None,
        }
    }

    pub(super) fn load_saved(selection: Selection) -> Result<Self> {
        selection.validate()?;
        ensure!(
            RUNTIMES.contains(&selection.runtime),
            "Unsupported saved wake runtime"
        );
        let bytes = if builtin_asset(&selection).is_some() {
            None
        } else {
            ensure!(
                selection.runtime == Runtime::MicroTflite,
                "Unsupported saved microWakeWord model"
            );
            let path = asset_path(&selection);
            let file = File::open(path)?;
            ensure!(
                file.metadata()?.len() <= MODEL_LIMIT,
                "Wake model exceeds the size limit"
            );
            let mut bytes = Vec::new();
            file.take(MODEL_LIMIT + 1).read_to_end(&mut bytes)?;
            ensure!(
                bytes.len() as u64 <= MODEL_LIMIT,
                "Wake model exceeds the size limit"
            );
            selection.verify_sha256(&bytes)?;
            Some(bytes)
        };
        Ok(Self { selection, bytes })
    }

    pub(super) fn load(self) -> Result<(Selection, TfliteModel)> {
        let (selection, model) = match (self.selection.runtime, self.bytes) {
            (Runtime::MicroWakeWord, None) => {
                let bytes =
                    builtin_asset(&self.selection).context("Unsupported microWakeWord model")?;
                (
                    Self::builtin().selection,
                    TfliteModel::load_micro_wake_word(bytes)?,
                )
            }
            (Runtime::MicroTflite, Some(bytes)) => (self.selection, TfliteModel::load(bytes)?),
            (Runtime::MicroTflite, None) => {
                let bytes =
                    builtin_asset(&self.selection).context("Missing embedded wake model")?;
                (self.selection, TfliteModel::load(bytes)?)
            }
            _ => goodwin_error::bail!("Unsupported wake model"),
        };
        Ok((selection, model))
    }
}

fn releases() -> &'static str {
    if cfg!(feature = "esp-emulator") {
        "http://192.168.4.1:8765/wake"
    } else {
        RELEASES
    }
}

pub(super) fn catalog() -> Result<Catalog> {
    let body = get(
        &format!("{}/latest/download/metadata.json", releases()),
        CATALOG_LIMIT as usize,
    )?;
    let mut releases = Catalog::parse(&body, RUNTIMES)?;
    releases.models.retain(|entry| {
        let selection = &entry.selection;
        match selection.runtime {
            Runtime::MicroWakeWord => {
                builtin_asset(selection).is_some() && entry.asset_size() == MICRO.len() as u64
            }
            _ => selection.id != model::WAKE_MODEL_ID && entry.asset_size() <= MODEL_LIMIT,
        }
    });
    if let Some(entry) = releases
        .models
        .iter_mut()
        .find(|entry| entry.selection.runtime == Runtime::MicroWakeWord)
    {
        entry.selection = Candidate::builtin().selection;
    } else {
        releases
            .models
            .push(Model::embedded(Candidate::builtin().selection, MICRO.len()));
    }
    Ok(releases)
}

pub(super) fn download(catalog: &Catalog, id: &str) -> Result<Option<Candidate>> {
    let Some(model) = catalog.models.iter().find(|model| model.selection.id == id) else {
        return Ok(None);
    };
    let selection = model.selection.clone();
    let bytes = if builtin_asset(&selection).is_some() {
        None
    } else {
        let url = format!(
            "{}/download/{}/{}",
            releases(),
            catalog.tag,
            model.asset_filename()
        );
        let bytes = get(&url, model.asset_size() as usize)?;
        model.verify_bytes(&bytes)?;
        Some(bytes)
    };
    Ok(Some(Candidate { selection, bytes }))
}

pub(super) fn save_asset(selection: &Selection, interpreter: &TfliteModel) -> Result<()> {
    if builtin_asset(selection).is_some() {
        return Ok(());
    }
    let path = asset_path(selection);
    let directory = path.parent().context("Missing wake model directory")?;
    fs::create_dir_all(directory)?;
    if path.exists() {
        if Candidate::load_saved(selection.clone()).is_ok() {
            return Ok(());
        }
        fs::remove_file(&path)?;
    }
    let temporary = directory.join("incoming.tflite");
    crate::diagnostics::flash_write(|| {
        let mut file = File::create(&temporary)?;
        file.write_all(interpreter.bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(temporary, path)
    })?;
    Ok(())
}

pub(super) fn remove_unused(active: &Selection) {
    let directory = Path::new(MOUNT).join("wake");
    let Ok(files) = fs::read_dir(directory) else {
        return;
    };
    let keep = asset_path(active);
    for item in files.flatten() {
        let path = item.path();
        if path != keep
            && path.extension().is_some_and(|kind| kind == "tflite")
            && let Err(error) = fs::remove_file(path)
        {
            log::warn!("Remove previous wake model: {error}");
        }
    }
}

fn asset_path(selection: &Selection) -> PathBuf {
    Path::new(MOUNT)
        .join("wake")
        .join(format!("{}.tflite", selection.sha256))
}
