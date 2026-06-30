# Security Policy

FFinder is pre-release and not yet suitable for production or enterprise deployment.

## Supported Versions

No released versions are currently supported. Security handling will formalize before public alpha.

## Reporting Security Issues

Report issues privately through GitHub private vulnerability reporting or GitHub Security Advisories when those repository features are enabled. If private reporting is unavailable, contact the project owner privately before public disclosure.

Do not disclose security issues publicly until the project has had a reasonable chance to assess and respond.

## MVP Security Posture

- FFinder uses explicit local system-wide metadata mode in MVP.
- MVP is not ACL-aware enterprise search.
- Filename and path metadata may reveal sensitive information.
- First-run or installer flows must warn users before enabling the service.
- Search permission and administrative permission must be separate.
- Remote API and content indexing are disabled or absent in MVP.

## Security Design References

- `docs/07_security_privacy_legal.md`
- `docs/12_phase_0_review.md`
- `docs/13_decision_log.md`
- `docs/16_unsafe_code_policy.md`
