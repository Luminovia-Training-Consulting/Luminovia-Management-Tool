# Source and supply-chain scans

Runtime and source security scans runs weekly and on demand for the exact default-branch revision. It reports separately from the existing push and pull request Security analysis workflow. A finding or a scan that cannot complete fails the corresponding audit job.

- Gitleaks scans the exact tracked source. Pass an ancestor SHA to inspect the subsequent commits for credentials removed before the tip. Output identifies the file, line, rule and commit. Credential bytes and raw scanner reports are not published. Keep user credentials out of Git and workflow variables.
- The full npm lockfile is checked with `npm audit` at low or higher severity, including development packages. The deployed Edge npm versions from function-level Deno lockfiles are checked through a CycloneDX inventory. The Trivy report must account for each supplied package. The root Deno JSR test-support modules are outside this deployed Edge npm check.
- Trivy scans the exact immutable Linux amd64 digest for every image in the maintained Hostinger and Academy Compose files. It fails on high or critical OS and application package findings, including findings without a fix. The vendored upstream sample Compose configurations are reference material.
- Release packaging retains the independent artifact credential check. Dependabot, pull-request dependency review and CodeQL remain active.

Both standalone scanner downloads are validated against the published SHA-256 for the pinned Linux x86-64 release asset. From a clean checkout with the Node version in `.node-version`, run the same checks as GitHub Actions:

```bash
bash scripts/security-scan.sh
```

Pass `source`, `dependencies` or `images` to run a single check. `source` accepts an optional second argument with the full ancestor SHA. The image log distinguishes an incomplete scan from advisory findings on each image. Record the source commit, scanner version, time and result when using a scan as acceptance evidence. Verify relevant advisories against maintained vendor records before deciding on image replacements.

`secret-fixtures.json` records specifically reviewed fictional test credentials, example values and provenance checksums. An entry binds the scanner rule and file path to the SHA-256 of the entire lines that produced its finding. A changed value or an additional finding must be reviewed again. Do not add a real credential as an exception. Rotate any confirmed exposure using the appropriate provider and record the affected commit without reproducing the value.
