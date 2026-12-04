use std::sync::{Arc, atomic::Ordering, mpsc};

use serde::Serialize;

use super::{
    Command, EspHttpConnection, Method, Panel, Request, Result, State, jobs::Outcome, problem,
    read_json, send_json, send_pending, send_ticket,
};
use crate::{
    panel_core::{InstallWakeModel, OperationTicket},
    platform::espidf::wake_models,
    wake_catalog::Selection,
};

#[derive(Clone, Serialize)]
#[serde(untagged)]
pub(super) enum Completion {
    Catalog {
        tag: String,
        models: Vec<Selection>,
        next: Option<usize>,
    },
    Installed(Selection),
}

pub(super) fn handle(
    mut request: Request<&mut EspHttpConnection<'_>>,
    panel: &Arc<Panel>,
) -> Result<()> {
    if !panel.wake_catalog {
        return problem(request, 404, "not_found");
    }
    if !panel.wifi_connected() {
        return problem(request, 409, "wifi_unavailable");
    }
    let install = if request.method() == Method::Put {
        match read_json::<InstallWakeModel>(&mut request) {
            Ok(install) if install.valid() => Some(install),
            _ => return problem(request, 400, "invalid_wake_model"),
        }
    } else {
        None
    };
    let Some(page) = super::catalogs::Page::parse(request.uri().split_once('?').map(|(_, q)| q))
    else {
        return problem(request, 400, "invalid_request");
    };
    if install.is_none()
        && let Some(catalog) = panel.wake_cache.get(&())
    {
        return send_json(request, &catalog_page(&catalog, &page));
    }
    let ticket = panel.wake_jobs.submit(
        "goodwin-wake-model",
        20 * 1024,
        (409, "wake_model_busy"),
        || {
            let panel = Arc::clone(panel);
            Ok(move || process(&panel, install, page))
        },
    );
    send_ticket(request, ticket)
}

pub(super) fn result(
    mut request: Request<&mut EspHttpConnection<'_>>,
    panel: &Panel,
) -> Result<()> {
    let Ok(ticket) = read_json::<OperationTicket>(&mut request) else {
        return problem(request, 400, "invalid_request");
    };
    match panel.wake_jobs.read(&ticket.operation, "wake_model_failed") {
        Ok(None) => send_pending(request),
        Ok(Some(completion)) => send_json(request, &completion),
        Err((status, code)) => problem(request, status, code),
    }
}

fn catalog_page(
    catalog: &crate::wake_catalog::Catalog,
    page: &super::catalogs::Page,
) -> Completion {
    let (models, next) = page.slice(&catalog.models);
    Completion::Catalog {
        tag: catalog.tag.clone(),
        models: models.iter().map(|m| m.selection.clone()).collect(),
        next,
    }
}

fn process(
    panel: &Panel,
    install: Option<InstallWakeModel>,
    page: super::catalogs::Page,
) -> Outcome<Completion> {
    let catalog = Arc::new(wake_models::catalog().map_err(|error| {
        log::warn!("Fetch wake model catalog: {error:#}");
        (502, "wake_catalog_unavailable")
    })?);
    panel.wake_cache.put((), Arc::clone(&catalog));
    let Some(install) = install else {
        return Ok(catalog_page(&catalog, &page));
    };
    if catalog.tag != install.tag {
        return Err((409, "wake_catalog_changed"));
    }
    let candidate = match wake_models::download(&catalog, &install.id) {
        Ok(Some(candidate)) => candidate,
        Ok(None) => return Err((404, "invalid_wake_model")),
        Err(error) => {
            log::warn!("Download wake model: {error:#}");
            return Err((502, "wake_model_failed"));
        }
    };
    let state = State::lock(&panel.state);
    if state.busy() || panel.firmware_busy() || panel.wake_model_busy.swap(true, Ordering::AcqRel) {
        return Err((409, "wake_model_busy"));
    }
    let (reply, receive) = mpsc::channel();
    let sent = crate::diagnostics::Queue::Device
        .send(&panel.command, Command::UseWakeModel(candidate, reply));
    drop(state);
    if sent.is_err() {
        panel.finish_wake_model_change();
        return Err((409, "wake_model_busy"));
    }
    match receive.recv() {
        Ok(Ok(selection)) => Ok(Completion::Installed(selection)),
        Ok(Err(error)) => {
            log::warn!("Activate wake model: {error:#}");
            Err((500, "wake_model_failed"))
        }
        Err(error) => {
            log::warn!("Await wake model activation: {error}");
            Err((503, "wake_model_failed"))
        }
    }
}
