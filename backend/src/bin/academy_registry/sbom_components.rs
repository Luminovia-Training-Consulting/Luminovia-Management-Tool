use serde::Serialize;
use sha2::{Digest, Sha256};

pub(super) struct Package {
    pub(super) path: String,
    pub(super) name: String,
    pub(super) version: String,
    pub(super) licence: String,
    pub(super) files: Vec<String>,
    pub(super) notices: Vec<String>,
}

#[derive(Serialize)]
struct License<'a> {
    name: &'a str,
}
#[derive(Serialize)]
struct LicenseWrap<'a> {
    license: License<'a>,
}
#[derive(Serialize)]
struct Property<'a> {
    name: &'static str,
    value: &'a str,
}
#[derive(Serialize)]
struct Component<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    #[serde(rename = "bom-ref")]
    bom_ref: String,
    name: &'a str,
    version: &'a str,
    licenses: Vec<LicenseWrap<'a>>,
    properties: Vec<Property<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    purl: Option<String>,
}
#[derive(Serialize)]
struct Metadata<'a> {
    component: App<'a>,
    properties: Vec<Property<'a>>,
}
#[derive(Serialize)]
struct App<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    name: &'static str,
    version: &'a str,
}
#[derive(Serialize)]
struct Bom<'a> {
    #[serde(rename = "bomFormat")]
    bom_format: &'static str,
    #[serde(rename = "specVersion")]
    spec_version: &'static str,
    version: u8,
    metadata: Metadata<'a>,
    components: Vec<Component<'a>>,
}

pub(super) fn render(
    revision: &str,
    edition: &str,
    mut packages: Vec<Package>,
    font: &[u8],
    font_notice: &str,
) -> Result<(String, String), &'static str> {
    // The trace supplies BTreeMap package order and sorted, unique files.
    let mut notices = vec![
        "Academy browser dependency licences".to_owned(),
        format!("Revision: {revision}"),
        format!("Edition: {edition}"),
    ];
    let mut components = Vec::with_capacity(packages.len() + 1);
    for package in &mut packages {
        notices.append(&mut package.notices);
        let encoded = package
            .name
            .strip_prefix('@')
            .map(|s| format!("%40{s}"))
            .unwrap_or_else(|| package.name.clone());
        let mut version = String::new();
        for b in package.version.bytes() {
            if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
                version.push(char::from(b));
            } else {
                use std::fmt::Write;
                let _ = write!(version, "%{b:02X}");
            }
        }
        components.push(Component {
            kind: "library",
            bom_ref: format!("npm:{}", package.path),
            name: &package.name,
            version: &package.version,
            purl: Some(format!("pkg:npm/{encoded}@{version}")),
            licenses: vec![LicenseWrap {
                license: License {
                    name: &package.licence,
                },
            }],
            properties: package
                .files
                .iter()
                .map(|value| Property {
                    name: "academy:shipped-in",
                    value,
                })
                .collect(),
        });
    }
    let digest = luminovia_backend::hex::encode_lower(&Sha256::digest(font));
    notices.push(format!(
        "### Space Grotesk — OFL-1.1 — space-grotesk-OFL.txt\n\n{}",
        font_notice.trim()
    ));
    components.push(Component {
        kind: "file",
        bom_ref: "asset:space-grotesk".into(),
        name: "Space Grotesk",
        version: &digest,
        purl: None,
        licenses: vec![LicenseWrap {
            license: License { name: "OFL-1.1" },
        }],
        properties: vec![Property {
            name: "academy:shipped-in",
            value: "brand/space-grotesk-latin-wght-normal.woff2",
        }],
    });
    let notice = notices.join("\n\n") + "\n";
    let notice_hash = luminovia_backend::hex::encode_lower(&Sha256::digest(notice.as_bytes()));
    let bom = Bom {
        bom_format: "CycloneDX",
        spec_version: "1.6",
        version: 1,
        metadata: Metadata {
            component: App {
                kind: "application",
                name: "Academy browser",
                version: revision,
            },
            properties: vec![
                Property {
                    name: "academy:edition",
                    value: edition,
                },
                Property {
                    name: "academy:dependency-notices-sha256",
                    value: &notice_hash,
                },
            ],
        },
        components,
    };
    let json = serde_json::to_string_pretty(&bom)
        .map_err(|_| "Academy browser dependency inventory differs from the signed delivery.")?;
    Ok((json + "\n", notice))
}
