# Security Policy

## Supported Versions

Only the latest beta release on `main` receives security and privacy fixes:

| Version | Supported |
| :--- | :--- |
| `0.2.1-beta` / `main` | Yes |
| `<= 0.2.0-beta` | No |

## Reporting a Vulnerability

Do not open public GitHub issues for exploitable security vulnerabilities, IPC bypasses, sandbox escapes, or local privilege issues.

Report vulnerabilities privately through GitHub Security Advisories on the repository:
`https://github.com/dezaetterg/take-web/security/advisories/new`

Include:
- Affected version or commit hash (`takeweb --version` or `git rev-parse HEAD`).
- Minimal reproduction steps or proof-of-concept page/script.
- Impact assessment (for example: IPC world leak, arbitrary scheme access, WebProcess crash, or filter/anti-FP bypass).

Non-exploitable bugs, site compatibility breakages, and GPU/compositor glitches can be filed publicly using the standard bug report issue template.

## Scope Notes

- Web content isolation relies on WebKitGTK 6.0 and Bubblewrap (`bwrap`); upstream WebKitGTK/JSC vulnerabilities depend on distribution WebKitGTK updates.
- See [PRIVACY.md](PRIVACY.md) for documented privacy protections and threat-model limits (TakeWeb does not mask your public IP address without a VPN or proxy).
