//! Exercise the full encrypted export with real age binaries. Only the two
//! container streams are synthetic. No live credentials or Docker are needed.
use super::{Containers, Source, export};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::cell::{Cell, RefCell};
use std::fs;
use std::io::{self, BufRead, Cursor, Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use zip::ZipArchive;

const SITE: &str = "11111111-1111-4111-8111-111111111111";
const OWNER: &str = "22222222-2222-4222-8222-222222222222";
const DOC: &str = "33333333-3333-4333-8333-333333333333";
const FILE: &str = "44444444-4444-4444-8444-444444444444";
const RELEASE: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const FORMAT: &str = "luminovia-academy-export/1";
const EDITION: &str = "customer-managed";
const PDF: &[u8] = b"%PDF-1.4\nFictional roster\x00\xff\n";
const SECTIONS: &[&str] = &[
    "organisations",
    "templates",
    "courses",
    "classes",
    "class_assignments",
    "sessions",
    "participants",
    "participant_memberships",
    "enrolments",
    "instructor_assignments",
    "attendance",
    "completion",
    "attendance_evidence",
    "file_links",
    "course_submission_links",
];

fn path() -> String {
    format!("{OWNER}/{DOC}/{FILE}")
}
fn digest(bytes: &[u8]) -> String {
    luminovia_backend::hex::encode_lower(&Sha256::digest(bytes))
}
fn evidence() -> Value {
    json!({"source":"academy_scan","resource_id":null,"version_id":FILE})
}

struct Fixture {
    _temp: tempfile::TempDir,
    root: PathBuf,
    key: PathBuf,
    recipient: String,
}
impl Fixture {
    fn new() -> Self {
        let temp = tempfile::Builder::new()
            .prefix("academy-export-")
            .tempdir_in("/tmp")
            .unwrap();
        let root = temp.path().join("academy");
        for dir in [
            "",
            "backups",
            "browser",
            "data",
            "data/postgres",
            "data/storage",
        ] {
            fs::DirBuilder::new()
                .mode(0o700)
                .create(root.join(dir))
                .unwrap();
        }
        let write = |name: &str, data: &str| {
            fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .mode(0o600)
                .open(root.join(name))
                .unwrap()
                .write_all(data.as_bytes())
                .unwrap();
        };
        let project = format!("academy-{}", SITE.replace('-', ""));
        write("installation.json",&json!({
        "version":1,"installation_id":SITE,"edition":EDITION,"compose_project":project,
        "backend_network":format!("{project}-backend"),"backup_directory":root.join("backups"),
        "data_directory":root.join("data"),"browser_directory":root.join("browser")
    }).to_string());
        write("browser/release.json",&json!({
        "version":1,"state":"browser-staged","release":{"installation_id":SITE,"edition":EDITION,"source_revision":RELEASE}
    }).to_string());
        write(
            "runtime.env",
            &format!(
                "COMPOSE_PROJECT_NAME={project}
ACADEMY_INSTALLATION_ID={SITE}
ACADEMY_EDITION={EDITION}
PORTAL_DATA_DIR={0}/data
PORTAL_WWW_DIR={0}/browser
PORTAL_BACKEND_NETWORK={project}-backend
POSTGRES_DB=postgres
SERVICE_ROLE_KEY=fictional-excluded-credential
",
                root.display()
            ),
        );
        for name in ["runtime.env.public.env", "runtime.env.notification.env"] {
            write(name, "PRIVATE=fictional-excluded-key\n");
        }
        write("data/postgres/PG_VERSION", "17");
        write("data/postgres/postmaster.pid", "123");
        let key = temp.path().join("export.agekey");
        let help = Command::new("age-keygen").arg("--help").output().unwrap();
        let mut generate = Command::new("age-keygen");
        if [&help.stdout, &help.stderr]
            .iter()
            .any(|b| String::from_utf8_lossy(b).contains("-pq"))
        {
            generate.arg("-pq=false");
        }
        assert!(
            generate
                .arg("-o")
                .arg(&key)
                .output()
                .unwrap()
                .status
                .success()
        );
        let public = Command::new("age-keygen")
            .arg("-y")
            .arg(&key)
            .output()
            .unwrap();
        assert!(public.status.success());
        let recipient = String::from_utf8(public.stdout).unwrap().trim().to_owned();
        Self {
            _temp: temp,
            root,
            key,
            recipient,
        }
    }
    fn run(&self, source: &Streams) -> io::Result<Value> {
        export(&self.root, SITE, RELEASE, &self.recipient, source)
    }
    fn reject(&self, source: &Streams, read: bool) {
        self.run(source).unwrap_err();
        assert_eq!(
            source.reads.take(),
            if read { vec![path()] } else { vec![] }
        );
        assert_eq!(fs::read_dir(self.root.join("backups")).unwrap().count(), 0);
    }
}

struct Streams {
    site: &'static str,
    name: String,
    data: Vec<u8>,
    trailer: &'static str,
    fail_db: bool,
    fail_object: bool,
    replace_storage: bool,
    inspected: Cell<usize>,
    reads: RefCell<Vec<String>>,
}
impl Default for Streams {
    fn default() -> Self {
        Self {
            site: SITE,
            name: path(),
            data: PDF.to_vec(),
            trailer: "@complete\n",
            fail_db: false,
            fail_object: false,
            replace_storage: false,
            inspected: Cell::new(0),
            reads: RefCell::default(),
        }
    }
}
impl Source for Streams {
    fn containers(&self, _root: &Path, id: &str) -> io::Result<Containers> {
        assert_eq!(id, SITE);
        let count = self.inspected.get();
        self.inspected.set(count + 1);
        Ok(Containers {
            db: "a".repeat(64),
            storage: if self.replace_storage && count > 0 {
                "c"
            } else {
                "b"
            }
            .repeat(64),
        })
    }
    fn database<T>(
        &self,
        consume: impl FnOnce(&mut dyn BufRead) -> io::Result<T>,
    ) -> io::Result<T> {
        let metadata = json!({"installation_id":self.site,"release":RELEASE,"edition":EDITION,"captured_at":"2026-11-22T00:00:00Z"});
        let file = json!({"id":FILE,"document_id":DOC,"object_path":self.name,"size_bytes":PDF.len(),"sha256":digest(PDF),
        "version":1,"mime_type":"application/pdf","original_name":"../../original.pdf"});
        let mut snapshot = format!("@metadata\n{metadata}\n");
        for &section in SECTIONS {
            snapshot.push_str(&format!("@{section}\n"));
            match section {
                "courses" => snapshot.push_str("{\"title\":\"Fiktiver Kurs – Å\"}\n"),
                "attendance_evidence" => snapshot.push_str(&format!("{}\n", evidence())),
                _ => {}
            }
        }
        snapshot.push_str(&format!("@files\n{file}\n{}", self.trailer));
        let value = consume(&mut snapshot.as_bytes())?;
        if self.fail_db {
            return Err(io::Error::other("snapshot producer failed"));
        }
        Ok(value)
    }
    fn object<T>(
        &self,
        name: &str,
        consume: impl FnOnce(&mut dyn Read) -> io::Result<T>,
    ) -> io::Result<T> {
        self.reads.borrow_mut().push(name.to_owned());
        let value = consume(&mut self.data.as_slice())?;
        if self.fail_object {
            return Err(io::Error::other("storage producer failed"));
        }
        Ok(value)
    }
}

#[test]
#[ignore = "requires age and age-keygen on PATH"]
fn encrypted_portable_package_excludes_private_credentials() {
    let fixture = Fixture::new();
    let source = Streams::default();
    let receipt = fixture.run(&source).unwrap();
    assert_eq!(source.reads.take(), vec![path()]);
    assert_eq!(receipt["format"], FORMAT);
    assert_eq!(receipt["installation_id"], SITE);
    assert_eq!(receipt["release"], RELEASE);
    let bundle = Path::new(receipt["export"].as_str().unwrap());
    assert_eq!(bundle.parent().unwrap(), fixture.root.join("backups"));
    assert_eq!(
        fs::metadata(bundle).unwrap().permissions().mode() & 0o7777,
        0o600
    );
    assert_eq!(receipt["sha256"], digest(&fs::read(bundle).unwrap()));
    let plain = Command::new("age")
        .args(["-d", "-i"])
        .arg(&fixture.key)
        .arg(bundle)
        .output()
        .unwrap();
    assert!(plain.status.success());
    let mut zip = ZipArchive::new(Cursor::new(plain.stdout)).unwrap();
    assert_eq!(zip.len(), SECTIONS.len() + 3);
    let mut member = |name: &str| {
        let mut bytes = Vec::new();
        zip.by_name(name).unwrap().read_to_end(&mut bytes).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("fictional-excluded"));
        bytes
    };
    let parse = |bytes: Vec<u8>| serde_json::from_slice::<Value>(&bytes).unwrap();
    assert_eq!(parse(member("metadata.json"))["format"], FORMAT);
    for &section in SECTIONS {
        let bytes = member(&format!("{section}.jsonl"));
        match section {
            "courses" => assert_eq!(parse(bytes)["title"], "Fiktiver Kurs – Å"),
            "attendance_evidence" => assert_eq!(parse(bytes), evidence()),
            _ => assert!(bytes.is_empty()),
        }
    }
    let file = format!("files/{FILE}");
    assert_eq!(member(&file), PDF);
    assert_eq!(
        parse(member("files.jsonl")),
        json!({"id":FILE,"document_id":DOC,"version":1,"mime_type":"application/pdf",
    "original_name":"../../original.pdf","size_bytes":PDF.len(),"sha256":digest(PDF),"archive_path":file})
    );
}

#[test]
#[ignore = "requires age and age-keygen on PATH"]
fn rejects_foreign_snapshot_and_unsafe_paths_before_storage_access() {
    let fixture = Fixture::new();
    fixture.reject(
        &Streams {
            site: OWNER,
            ..Streams::default()
        },
        false,
    );
    for name in [
        "../wrong",
        "/foreign",
        "double//path",
        "path%2fother",
        &format!("{OWNER}/{DOC}/{SITE}"),
    ] {
        fixture.reject(
            &Streams {
                name: name.to_owned(),
                ..Streams::default()
            },
            false,
        );
    }
}

#[test]
#[ignore = "requires age and age-keygen on PATH"]
fn missing_corrupt_or_extra_object_bytes_leave_no_archive() {
    let fixture = Fixture::new();
    for data in [vec![], vec![b'x'; PDF.len()], [PDF, b"x"].concat()] {
        fixture.reject(
            &Streams {
                data,
                ..Streams::default()
            },
            true,
        );
    }
}

#[test]
#[ignore = "requires age and age-keygen on PATH"]
fn requires_final_completion_and_successful_exit_of_both_producers() {
    let fixture = Fixture::new();
    for trailer in ["", "@complete\n@sealed\n"] {
        fixture.reject(
            &Streams {
                trailer,
                ..Streams::default()
            },
            false,
        );
    }
    fixture.reject(
        &Streams {
            fail_db: true,
            ..Streams::default()
        },
        false,
    );
    fixture.reject(
        &Streams {
            fail_object: true,
            ..Streams::default()
        },
        true,
    );
}

#[test]
#[ignore = "requires age and age-keygen on PATH"]
fn changed_container_blocks_publication_after_successful_transfer() {
    let fixture = Fixture::new();
    let source = Streams {
        replace_storage: true,
        ..Streams::default()
    };
    fixture.reject(&source, true);
    assert!(source.inspected.get() >= 2);
}
