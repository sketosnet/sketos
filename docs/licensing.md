# Licensing and dependencies

Sketos is released under the [MIT license](../LICENSE). Third-party dependencies retain their own licenses.

## Proposed dependency record

For each bundled library, executable, image, font, icon, codec or model, record the following with the release.

- Project, source URL, exact version or revision, integrity digest and local modifications.
- SPDX license expression, exceptions, copyright, required notices, source delivery obligations and reviewer.
- Link, bundle, invoke or communicate over a protocol. Record which artifacts and transitive dependencies actually ship.
- Access to sensitive data, supported platforms, maintainer activity, security reporting route and response owner.
- Backup compatibility, migration test, replacement option and cost of losing upstream support.

## Release checks

Generate a software bill of materials from the shipped artifacts. Compare it with the reviewed inventory. Resolve unknown or incompatible terms, include required notices and source materials, verify clean builds, and test an update with a dependency removed. Apply a separate review to catalog listings and explain whether Sketos distributes the package or directs owners upstream.

Use the [Open Source Definition](https://opensource.org/osd), [SPDX License List](https://spdx.org/licenses/), [OpenChain compliance resources](https://openchainproject.org/license-compliance) and [guidance on unlicensed projects](https://choosealicense.com/no-permission/) as starting points. Review the actual license texts before adopting a policy.
