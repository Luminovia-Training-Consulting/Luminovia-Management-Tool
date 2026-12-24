//! Server-owned file verification policy, independent of scanner transport.

use std::future::Future;

pub const FILE_VALIDATION_RECEIPT: &str = "Luminovia file format validation v1";

pub const SCANNER_PREFIX: &str = "ClamAV ";
pub const ACADEMY_FORMAT: &str = "Academy file validation v1 (no malware scan)";

pub fn format_receipt(version: &str, edition: &str) -> bool {
    version == FILE_VALIDATION_RECEIPT
        || (version == ACADEMY_FORMAT
            && matches!(edition, "customer-managed" | "customer-self-hosted"))
}

/// For versions already marked clean. Historical format-only receipts
/// from customer installations do not confer access in the internal edition.
pub fn accepted_file_receipt(version: &str, edition: &str) -> bool {
    version.starts_with(SCANNER_PREFIX) || format_receipt(version, edition)
}

#[derive(Clone, Copy)]
pub struct ScannerConfiguration<'a> {
    pub mode: Option<&'a str>,
    pub hostname: Option<&'a str>,
    pub port: Option<&'a str>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ScanResult {
    pub clean: bool,
    pub version: String,
}

#[derive(Clone, PartialEq, Eq)]
pub enum VerificationReceipt {
    FormatOnly { clean: bool, version: &'static str },
    Scanner(ScanResult),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ConfigurationError {
    ScannerConfiguration,
}

/// Validate scanner configuration before invoking the supplied scanner.
/// The scanner callback owns transport and its error type is returned unchanged.
pub async fn verify<'a, F, Fut, E>(
    configuration: ScannerConfiguration<'a>,
    bytes: &'a [u8],
    scan: F,
) -> Result<VerificationReceipt, VerificationError<E>>
where
    F: FnOnce(&'a [u8], &'a str, u16) -> Fut + Send,
    Fut: Future<Output = Result<ScanResult, E>> + Send + 'a,
    E: Send,
{
    let scanner = match scanner_target(configuration) {
        Ok(target) => target,
        Err(err) => return Err(VerificationError::Configuration(err)),
    };

    match scanner {
        None => Ok(VerificationReceipt::FormatOnly {
            clean: true,
            version: FILE_VALIDATION_RECEIPT,
        }),
        Some((hostname, port)) => scan(bytes, hostname, port)
            .await
            .map(VerificationReceipt::Scanner)
            .map_err(VerificationError::Scanner),
    }
}

pub enum VerificationError<E> {
    Configuration(ConfigurationError),
    Scanner(E),
}

pub fn scanner_target(
    configuration: ScannerConfiguration<'_>,
) -> Result<Option<(&str, u16)>, ConfigurationError> {
    let ScannerConfiguration {
        mode,
        hostname,
        port,
    } = configuration;
    if matches!(mode, None | Some("off")) && hostname.is_none() && port.is_none() {
        return Ok(None);
    }

    let hostname = hostname
        .filter(|host| valid_hostname(host))
        .ok_or(ConfigurationError::ScannerConfiguration)?;
    if mode != Some("required") {
        return Err(ConfigurationError::ScannerConfiguration);
    }
    let port = match port {
        None => 3310,
        Some(value) => parse_port(value).ok_or(ConfigurationError::ScannerConfiguration)?,
    };
    Ok(Some((hostname, port)))
}

fn valid_hostname(hostname: &str) -> bool {
    let bytes = hostname.as_bytes();
    (1..=63).contains(&bytes.len())
        && bytes[0].is_ascii_alphanumeric()
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || *byte == b'-')
}

fn parse_port(port: &str) -> Option<u16> {
    if port.is_empty() || port.len() > 5 || !port.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    if port.starts_with('0') {
        return None;
    }
    let value = port.parse::<u16>().ok()?;
    (value > 0).then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{future::Future, pin::pin, task::Waker};

    fn run<F: Future>(future: F) -> F::Output {
        let waker = Waker::noop();
        let mut context = std::task::Context::from_waker(waker);
        match pin!(future).as_mut().poll(&mut context) {
            std::task::Poll::Ready(value) => value,
            std::task::Poll::Pending => panic!("test future unexpectedly pending"),
        }
    }

    async fn borrowed_scanner(bytes: &[u8], hostname: &str, port: u16) -> Result<ScanResult, ()> {
        assert_eq!(bytes, &[1, 8, 3]);
        assert_eq!(hostname, "portal-clamav");
        assert_eq!(port, 3320);
        Ok(ScanResult {
            clean: false,
            version: "fictional scanner 0.1".to_owned(),
        })
    }

    fn assert_send<T: Send>(_: &T) {}

    #[test]
    fn borrowed_scan_future_is_send() {
        let bytes = [1, 8, 3];
        let future = borrowed_scanner(&bytes, "portal-clamav", 3320);
        assert_send(&future);
    }

    #[test]
    fn format_only_receipt_needs_no_scanner() {
        for mode in [None, Some("off")] {
            let result = run(verify(
                ScannerConfiguration {
                    mode,
                    hostname: None,
                    port: None,
                },
                &[1],
                |_, _, _| async {
                    Ok::<_, ()>(ScanResult {
                        clean: false,
                        version: "unused".to_owned(),
                    })
                },
            ));
            assert!(matches!(
                result,
                Ok(VerificationReceipt::FormatOnly {
                    clean: true,
                    version: FILE_VALIDATION_RECEIPT
                })
            ));
        }
    }

    #[test]
    fn required_scanner_receives_server_configured_target_and_preserves_verdict() {
        let bytes = [1, 8, 3];
        let version = "fictional scanner 0.1";
        let verdict = ScanResult {
            clean: false,
            version: version.to_owned(),
        };
        let result = run(verify(
            ScannerConfiguration {
                mode: Some("required"),
                hostname: Some("portal-clamav"),
                port: Some("3320"),
            },
            &bytes,
            borrowed_scanner,
        ));
        assert!(
            matches!(result, Ok(VerificationReceipt::Scanner(value)) if value.version == version && value == verdict)
        );
    }

    #[test]
    fn invalid_or_partial_configuration_never_calls_scanner() {
        let cases = [
            ScannerConfiguration {
                mode: Some("required"),
                hostname: None,
                port: None,
            },
            ScannerConfiguration {
                mode: None,
                hostname: Some("clamav"),
                port: None,
            },
            ScannerConfiguration {
                mode: Some("off"),
                hostname: Some("clamav"),
                port: None,
            },
            ScannerConfiguration {
                mode: Some(""),
                hostname: Some("clamav"),
                port: None,
            },
            ScannerConfiguration {
                mode: Some("required"),
                hostname: Some("https://foreign.example.invalid"),
                port: None,
            },
            ScannerConfiguration {
                mode: Some("required"),
                hostname: Some("clamav"),
                port: Some("3310x"),
            },
            ScannerConfiguration {
                mode: Some("required"),
                hostname: Some("clamav"),
                port: Some("65536"),
            },
            ScannerConfiguration {
                mode: Some("required"),
                hostname: Some("clamav"),
                port: Some("0"),
            },
        ];
        for configuration in cases {
            let result = run(verify(configuration, &[1], |_, _, _| async {
                Err::<ScanResult, _>("scanner unexpectedly called")
            }));
            assert!(matches!(
                result,
                Err(VerificationError::Configuration(
                    ConfigurationError::ScannerConfiguration
                ))
            ));
        }
    }

    #[test]
    fn scanner_failure_is_not_replaced_by_format_only_receipt() {
        let result = run(verify(
            ScannerConfiguration {
                mode: Some("required"),
                hostname: Some("clamav"),
                port: None,
            },
            &[1],
            |_, _, _| async { Err::<ScanResult, _>("scanner unavailable") },
        ));
        assert!(matches!(
            result,
            Err(VerificationError::Scanner("scanner unavailable"))
        ));
    }
}
