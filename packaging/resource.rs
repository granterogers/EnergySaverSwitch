// Shared by both programs: icon, version details and manifest.
use std::{env, fs, path::Path};

fn ico() -> Vec<u8> {
    use tm_core::icon::{render, Mark, DARK};
    let sizes = [16u32, 20, 24, 32, 40, 48, 64, 256];
    let mut dir = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    let mut data: Vec<u8> = Vec::new();
    let mut offset = 6 + 16 * sizes.len() as u32;
    for s in sizes {
        // A light tile keeps the dark outline visible on any background.
        let art = render(s, Mark::Endurance, DARK);
        let mask = (s.div_ceil(32) * 4 * s) as usize;
        let mut img = Vec::new();
        for v in [40, s, s * 2] {
            img.extend_from_slice(&v.to_le_bytes());
        }
        img.extend_from_slice(&[1, 0, 32, 0]);
        img.extend_from_slice(&[0; 24]);
        for y in (0..s).rev() {
            for x in 0..s {
                let i = ((y * s + x) * 4) as usize;
                let n = s as f32;
                let (r, half) = (n * 0.22, n / 2.0);
                let q = |v: u32| (v as f32 + 0.5 - half).abs() - half + r;
                let (qx, qy) = (q(x), q(y));
                let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r;
                let tile = (0.5 - d).clamp(0.0, 1.0);
                let a = f32::from(art[i + 3]) / 255.0;
                let mix = |c: u8, bg: f32| (f32::from(c) * a + bg * (1.0 - a)) as u8;
                img.extend_from_slice(&[mix(art[i + 2], 247.0), mix(art[i + 1], 241.0), mix(art[i], 242.0), (tile * 255.0) as u8]);
            }
        }
        img.resize(img.len() + mask, 0);
        let b = if s == 256 { 0 } else { s as u8 };
        dir.extend_from_slice(&[b, b, 0, 0, 1, 0, 32, 0]);
        dir.extend_from_slice(&(img.len() as u32).to_le_bytes());
        dir.extend_from_slice(&offset.to_le_bytes());
        offset += img.len() as u32;
        data.extend(img);
    }
    dir.extend(data);
    dir
}

fn embed(description: &str, file: &str) {
    println!("cargo:rerun-if-changed=../../packaging");
    println!("cargo:rerun-if-changed=../core/src/icon.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = env::var("OUT_DIR").unwrap();
    let out = Path::new(&out);
    fs::write(out.join("app.ico"), ico()).unwrap();
    fs::copy("../../packaging/app.manifest", out.join("app.manifest")).unwrap();
    let v = env::var("CARGO_PKG_VERSION").unwrap();
    let commas = format!("{},0", v.replace('.', ","));
    let rc = format!(
        r#"#pragma code_page(65001)
1 ICON "app.ico"
1 24 "app.manifest"
1 VERSIONINFO
FILEVERSION {commas}
PRODUCTVERSION {commas}
FILEOS 0x40004
FILETYPE 1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "FileDescription", "{description}"
      VALUE "FileVersion", "{v}"
      VALUE "ProductName", "Travel Mode"
      VALUE "ProductVersion", "{v}"
      VALUE "OriginalFilename", "{file}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    );
    let path = out.join("app.rc");
    fs::write(&path, rc).unwrap();
    embed_resource::compile(&path, embed_resource::NONE).manifest_required().unwrap();
}
