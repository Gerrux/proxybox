//! Share text, vector paths and geometry with the web client. No JS runtime or
//! Node toolchain is involved. Fail the build on unknown dictionary syntax.
use regex::Regex;
use serde_json::{Value, json};
use std::{env, fs, path::PathBuf};
fn read(name: &str) -> String {
    let path = format!("../ui/app-shell/src/{name}");
    println!("cargo:rerun-if-changed={path}");
    fs::read_to_string(path).unwrap().replace("\r\n", "\n")
}
fn write(name: &str, data: Value) {
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join(name),
        data.to_string(),
    )
    .unwrap();
}
fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=desktop.rc");
        println!("cargo:rerun-if-changed=../src-tauri/icons/icon.ico");
        let config_path = "../src-tauri/tauri.conf.json";
        println!("cargo:rerun-if-changed={config_path}");
        let config: Value = serde_json::from_str(&fs::read_to_string(config_path).unwrap()).unwrap();
        println!("cargo:rustc-env=PROXYBOX_APP_ID={}", config["identifier"].as_str().unwrap());
        let version = env!("CARGO_PKG_VERSION");
        let defines = [
            format!("FILE_VERSION={},0", version.replace('.', ",")),
            format!("VERSION_STRING=\"{version}\""),
        ];
        embed_resource::compile("desktop.rc", &defines)
            .manifest_required()
            .expect("Windows application resources");
    }
    let src = read("i18n.ts");
    let section = Regex::new(r"(?s)const ([A-Z]{2})(?:: typeof RU)? = \{\n(.*?)\n\};").unwrap();
    let entry = Regex::new(r"(?m)^  (\w+):\s*").unwrap();
    let literal = Regex::new(r#""(?:[^"\\]|\\.)*"|\x60[^\x60]*\x60"#).unwrap();
    let mut locales = json!({});
    for part in section.captures_iter(&src) {
        let body = part[2]
            .lines()
            .filter(|l| !l.trim().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        let fields = entry.captures_iter(&body).collect::<Vec<_>>();
        let mut dict = json!({});
        for (i, key) in fields.iter().enumerate() {
            let end = fields
                .get(i + 1)
                .map_or(body.len(), |c| c.get(0).unwrap().start());
            let mut expr = body[key.get(0).unwrap().end()..end]
                .trim()
                .trim_end_matches(',')
                .to_owned();
            if expr.starts_with('(') {
                let (args, template) = expr.split_once("=>").unwrap();
                let mut result = template
                    .trim()
                    .replace(r#".toLocaleString("fa-IR")"#, "")
                    .replace("${Math.round(sec / 60)}", "{1}");
                for (idx, arg) in args.trim().trim_matches(['(', ')']).split(',').enumerate() {
                    let name = arg.split_once(':').unwrap().0.trim();
                    result = result.replace(&format!("${{{name}}}"), &format!("{{{idx}}}"));
                }
                expr = result;
            }
            let pieces = literal
                .find_iter(&expr)
                .map(|m| m.as_str())
                .filter(|s| *s != "\"\"")
                .map(|s| {
                    if s.starts_with('"') {
                        serde_json::from_str::<String>(s).unwrap()
                    } else {
                        s.trim_matches(char::from(96)).to_owned()
                    }
                })
                .collect::<Vec<_>>();
            let pieces = if expr.starts_with('"') {
                vec![pieces.concat()]
            } else {
                pieces
            };
            assert_eq!(
                pieces.len(),
                match &key[1] {
                    "imported" => 3,
                    "connsNote" | "connsFound" | "histSpan" => 2,
                    _ => 1,
                },
                "{} {} {expr}",
                &part[1],
                &key[1]
            );
            assert!(!expr.contains("${"), "{expr}");
            dict[&key[1]] = json!(pieces);
        }
        locales[&part[1]] = dict;
    }
    assert_eq!(locales.as_object().unwrap().len(), 6);
    for dict in locales.as_object().unwrap().values() {
        assert_eq!(
            dict.as_object().unwrap().keys().collect::<Vec<_>>(),
            locales["RU"]
                .as_object()
                .unwrap()
                .keys()
                .collect::<Vec<_>>()
        );
    }
    write("translations.json", locales);
    let paths = Regex::new(r#"(?m)^  (\w+): "([^"]+)","#).unwrap();
    let mut icons = json!({});
    let ui = read("ui.tsx");
    for cap in paths.captures_iter(
        ui.split_once("const ICONS = {")
            .unwrap()
            .1
            .split_once("} as const")
            .unwrap()
            .0,
    ) {
        icons[&cap[1]] = json!(&cap[2]);
    }
    let path = Regex::new(r#"\bd="([^"]+)""#).unwrap();
    icons["gear"] = json!(&path.captures(&read("TitleBar.tsx")).unwrap()[1]);
    icons["mark"] = json!(
        &path
            .captures(ui.split_once("export function Mark(").unwrap().1)
            .unwrap()[1]
    );
    write("icons.json", icons);
    let map = read("worldmap.ts");
    let mut data = json!({"shapes":{},"places":{}});
    for cap in paths.captures_iter(&map) {
        data["shapes"][&cap[1]] = json!(&cap[2]);
    }
    for cap in Regex::new(r"(\w+):(\[[\d,]+\])")
        .unwrap()
        .captures_iter(&map)
    {
        data["places"][&cap[1]] = serde_json::from_str(&cap[2]).unwrap();
    }
    assert!(data["places"]["FI"].is_array() && data["shapes"]["FI"].is_string());
    write("map.json", data);
}
