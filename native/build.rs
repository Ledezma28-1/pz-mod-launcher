use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::Path;

use serde_json::Value;

fn main() {
    slint_build::compile("ui/app.slint").unwrap();
    let out = std::env::var("OUT_DIR").unwrap();
    let read = |p: &str| {
        println!("cargo:rerun-if-changed={p}");
        std::fs::read_to_string(p)
            .unwrap_or_else(|e| panic!("{p}: {e}"))
            .replace("\r\n", "\n")
    };
    let mut code = String::new();
    for (name, file) in [("ES", "texts/es.json"), ("EN", "texts/en.json")] {
        let list: BTreeMap<String, String> = serde_json::from_str(&read(file)).expect(file);
        let list: Vec<_> = list.into_iter().collect();
        writeln!(code, "pub static {name}: &[(&str, &str)] = &{list:?};").unwrap();
    }
    let errors: Vec<(String, String)> =
        serde_json::from_str(&read("texts/errors.json")).expect("texts/errors.json");
    writeln!(code, "pub static ERRORS: &[(&[Part], &str)] = &[").unwrap();
    for (message, en) in errors {
        writeln!(code, "(&[{}], {en:?}),", pieces(&message).join(", ")).unwrap();
    }
    code.push_str("];\n");
    writeln!(code, "pub static CSS: &str = {:?};", read("colors.css")).unwrap();
    println!("cargo:rerun-if-env-changed=PZMM_TEST_CONF");
    let conf = std::env::var("PZMM_TEST_CONF")
        .ok()
        .filter(|_| std::env::var_os("CARGO_FEATURE_UPDATE_TEST").is_some());
    let conf: Value = serde_json::from_str(&read(conf.as_deref().unwrap_or("tauri.conf.json")))
        .expect("the configuration");
    let value = |at: &str| {
        let v = conf.pointer(at).and_then(Value::as_str);
        v.unwrap_or_else(|| panic!("no {at} in the configuration"))
    };
    for (name, at) in [
        ("VERSION", "/version"),
        ("UPDATE_KEY", "/plugins/updater/pubkey"),
        ("UPDATE_URL", "/plugins/updater/endpoints/0"),
    ] {
        writeln!(code, "pub static {name}: &str = {:?};", value(at)).unwrap();
    }
    std::fs::write(Path::new(&out).join("texts.rs"), code).unwrap();
    if std::env::var("CARGO_CFG_WINDOWS").is_ok() {
        resources(Path::new(&out), value("/productName"), value("/version"));
    }
}

fn resources(out: &Path, name: &str, version: &str) {
    let numbers = version
        .split(['.', '-'])
        .take(3)
        .collect::<Vec<_>>()
        .join(",");
    let icon = std::path::absolute("icons/icon.ico").unwrap();
    println!("cargo:rerun-if-changed={}", icon.display());
    std::fs::write(out.join("app.manifest"), MANIFEST).unwrap();
    let text = format!(
        r#"1 ICON {icon:?}
1 24 "app.manifest"
1 VERSIONINFO FILEVERSION {numbers},0 PRODUCTVERSION {numbers},0 FILEOS 0x40004 FILETYPE 1
{{ BLOCK "StringFileInfo" {{ BLOCK "040904b0" {{
VALUE "ProductName", "{name}" VALUE "FileDescription", "{name}"
VALUE "ProductVersion", "{version}" VALUE "FileVersion", "{version}" }} }}
BLOCK "VarFileInfo" {{ VALUE "Translation", 0x409, 1200 }} }}
"#
    );
    std::fs::write(out.join("app.rc"), text).unwrap();
    let kits = std::env::var("ProgramFiles(x86)").unwrap() + r"\Windows Kits\10\bin";
    let mut found: Vec<_> = std::fs::read_dir(&kits)
        .unwrap_or_else(|e| panic!("the Windows SDK is not in {kits}: {e}"))
        .flatten()
        .map(|d| d.path().join(r"x64\rc.exe"))
        .filter(|p| p.is_file())
        .collect();
    found.sort();
    let compiler = found.pop().expect("rc.exe, of the Windows SDK");
    let done = std::process::Command::new(compiler)
        .args(["/nologo", "app.rc"])
        .current_dir(out)
        .status()
        .unwrap();
    assert!(done.success(), "rc.exe failed");
    println!(
        "cargo:rustc-link-arg-bins={}",
        out.join("app.res").display()
    );
}

const MANIFEST: &str = r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <dependency><dependentAssembly>
    <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0"
      processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*" />
  </dependentAssembly></dependency>
</assembly>
"#;

fn pieces(line: &str) -> Vec<String> {
    let whole = line.strip_prefix('^').and_then(|l| l.strip_suffix('$'));
    let mut rest = whole.unwrap_or_else(|| panic!("not a whole message: {line}"));
    let mut parts = Vec::new();
    let mut text = String::new();
    while let Some(c) = rest.chars().next() {
        if c == '(' {
            const JAR: &str = r"([\w.]+\.(?:jar|dll))";
            let (group, after) = match rest.strip_prefix(JAR) {
                Some(after) => (JAR, after),
                None => rest[1..].split_once(')').unwrap(),
            };
            if !text.is_empty() {
                parts.push(format!("Part::Text({:?})", std::mem::take(&mut text)));
            }
            parts.push(match group {
                ".+" => "Part::Any".into(),
                ".+?" => "Part::Least".into(),
                JAR => "Part::JarOrDll".into(),
                ".*" => "Part::AnyOrNone".into(),
                r"\S+" => "Part::Word".into(),
                g if g
                    .split('|')
                    .all(|x| x.chars().all(|c| c.is_alphanumeric() || " .-_".contains(c))) =>
                {
                    format!("Part::OneOf(&{:?})", g.split('|').collect::<Vec<_>>())
                }
                g => panic!("a pattern the native interface does not know: ({g}) in {line}"),
            });
            rest = after;
            continue;
        }
        if c == '\\' {
            text.push(rest.chars().nth(1).unwrap());
            rest = &rest[2..];
            continue;
        }
        assert!(
            !"[]{}*+?|".contains(c),
            "a pattern the native interface does not know: {c} in {line}"
        );
        text.push(c);
        rest = &rest[c.len_utf8()..];
    }
    if !text.is_empty() {
        parts.push(format!("Part::Text({text:?})"));
    }
    parts
}
