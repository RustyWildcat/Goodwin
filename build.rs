use std::env;
use std::path::PathBuf;

#[path = "native/wamr/build.rs"]
mod wamr;

fn main() {
    build_plugin_catalog();
    let esp = env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("espidf");
    let mut selected = [
        ("CARGO_FEATURE_MODEL_LITE", "lite"),
        ("CARGO_FEATURE_MODEL_LITE2", "lite2"),
        ("CARGO_FEATURE_MODEL_LITE2NC", "lite2nc"),
        ("CARGO_FEATURE_MODEL_MINI1", "mini1"),
        ("CARGO_FEATURE_MODEL_MINI2", "mini2"),
        ("CARGO_FEATURE_MODEL_MINI2NC", "mini2nc"),
        ("CARGO_FEATURE_MODEL_MINI3", "mini3"),
        ("CARGO_FEATURE_MODEL_MINI3PRO", "mini3pro"),
        ("CARGO_FEATURE_MODEL_ESP32S3_GENERIC", "esp32s3-generic"),
    ]
    .into_iter()
    .filter_map(|(feature, model)| env::var_os(feature).map(|_| model));
    let model = selected
        .next()
        .unwrap_or(if esp { "esp32s3-generic" } else { "native" });
    assert!(
        selected.next().is_none() && esp == (model == "esp32s3-generic"),
        "Select one model compatible with the platform"
    );
    println!(
        "cargo:rustc-check-cfg=cfg(goodwin_model, values(\"native\", \"lite\", \"lite2\", \"lite2nc\", \"mini1\", \"mini2\", \"mini2nc\", \"mini3\", \"mini3pro\", \"esp32s3-generic\"))"
    );
    println!("cargo:rustc-cfg=goodwin_model=\"{model}\"");
    println!("cargo:rustc-env=GOODWIN_MODEL={model}");
    println!(
        "cargo:rustc-env=GOODWIN_BUILD_TARGET={}",
        env::var("TARGET").unwrap()
    );

    if esp {
        assert_eq!(
            env::var("TARGET").as_deref(),
            Ok("xtensa-esp32s3-espidf"),
            "Goodwin's ESP-IDF adapter targets ESP32-S3"
        );
        embuild::espidf::sysenv::output();
    }
    let linux = env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux");
    let wake_tflite = env::var_os("CARGO_FEATURE_WAKE_TFLITE").is_some();
    assert!(
        esp || wake_tflite || env::var_os("CARGO_FEATURE_WAKE_ONNX").is_some(),
        "Select wake-onnx or wake-tflite for the Station build"
    );
    println!("cargo:rerun-if-env-changed=GOODWIN_NATIVE_SANITIZERS");
    let sanitize = env::var_os("GOODWIN_NATIVE_SANITIZERS").is_some();
    if sanitize {
        assert_eq!(
            env::var("TARGET").as_deref(),
            Ok("x86_64-unknown-linux-gnu"),
            "Native sanitizers require x86-64 GNU/Linux"
        );
        println!("cargo:rustc-link-lib=dylib=asan");
        println!("cargo:rustc-link-lib=dylib=ubsan");
    }
    if (esp || linux) && env::var_os("CARGO_FEATURE_WASM_PLUGINS").is_some() {
        wamr::link(esp, sanitize);
    }
    if wake_tflite {
        link_tflite(sanitize);
    }
}

fn build_plugin_catalog() {
    use serde_json::{Value, json};
    use std::fs;

    let mut entries = Vec::new();
    let packages: std::collections::BTreeMap<String, String> =
        serde_json::from_str(include_str!("shared/official-plugins.json")).unwrap();
    for (id, target) in packages {
        let path = format!("plugins/{id}/manifest.json");
        println!("cargo:rerun-if-changed={path}");
        let manifest: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        assert_eq!(manifest["id"], id);
        let linux_only = ["wasmWebSocket", "wasmAudio", "wasmSmartDns"]
            .iter()
            .any(|key| manifest.get(key).is_some());
        entries.push(json!({
            "id": id, "title": manifest["title"], "version": manifest["version"], "target": target,
            "linux_only": linux_only,
        }));
    }
    let path = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("plugin-catalog.json");
    fs::write(path, serde_json::to_vec(&entries).unwrap()).unwrap();
}

fn link_tflite(sanitize: bool) {
    let target = env::var("TARGET").expect("Cargo sets TARGET");
    let variant = match target.as_str() {
        "aarch64-unknown-linux-musl" => "aarch64-musl",
        "x86_64-unknown-linux-gnu" => "native",
        "xtensa-esp32s3-espidf" => "esp32s3",
        _ => panic!("wake-tflite is unsupported on {target}"),
    };
    let dir = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("Cargo sets manifest dir"))
        .join("target/wake-tflite")
        .join(if sanitize {
            "native-sanitized"
        } else {
            variant
        });
    let libraries = dir.join("lib");
    for library in ["goodwin_wake_tflite", "tflm_micro"] {
        let file = libraries.join(format!("lib{library}.a"));
        println!("cargo:rerun-if-changed={}", file.display());
        assert!(
            file.is_file(),
            "Missing {}. Run python scripts/build-wake-tflite.py --target {variant}{}",
            file.display(),
            if sanitize { " --sanitize" } else { "" },
        );
    }
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rustc-link-search=native={}", libraries.display());
    println!("cargo:rustc-link-lib=static=goodwin_wake_tflite");
    println!("cargo:rustc-link-lib=static=tflm_micro");
    if variant == "native" {
        println!("cargo:rustc-link-lib=dylib=stdc++");
    }
    if variant == "esp32s3" {
        let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo sets output dir"));
        for name in [
            "goodwin-micro-int8.tflite",
            "microwakeword/goodwin-microwakeword.tflite",
        ] {
            let model = dir.join(name);
            println!("cargo:rerun-if-changed={}", model.display());
            std::fs::copy(&model, out.join(model.file_name().expect("model filename")))
                .unwrap_or_else(|error| {
                    panic!(
                        "Read {}: {error}. Run python scripts/build-wake-tflite.py --target esp32s3",
                        model.display()
                    )
                });
        }
    }
}
