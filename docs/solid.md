# Solid Pods and data portability

[Project overview](../README.md) · [Decision 0001](decisions/0001-solid.md) · [Identity](identity.md)

**Established direction** · R7. Solid interoperability shapes Sketos's identity, data, permission and recovery models from the beginning. A Pod is a personal online data store that applications can access through shared protocols. The implementation and exact conformance target remain open.

## Sequence after standalone Core

Exercise the authorization and revision contract with a neutral fixture before shipping a first-party editor. A Markdown object can be treated as bytes by Core. Rendering and text interpretation belong to Notes. Cold start and restoration of a host with no applications require neither an external identity provider nor a Solid client. The [local client trial](preview.md) supports owner-issued, revocable Markdown access with a revision validator and linked Turtle metadata. External hosting, Solid-OIDC and general Pod access stay disabled.

## First interoperability profile

**Proposal.** A household member creates a Markdown note and authorizes an independent Solid client to access it. Give the note a stable internal ID, a documented HTTPS resource URL and a revision validator. The URL must survive a rename within the same origin. A companion metadata resource may describe title, content type and relationships using RDF, the graph data model used for linked data.

| Information | Authoritative representation in this proposal | Rule for clients |
| --- | --- | --- |
| Note text | One versioned Markdown resource | Both editors see the same bytes. A stale conditional write must fail. |
| Attachments | Independently addressed binary resources | A link never confers permission on its own. |
| Title and relationships | Defined metadata fields with a documented mapping | Avoid disclosing inaccessible resource names in listings or metadata. Preserve unknown fields or reject unsafe rewrites. |
| Person | Local principal linked to a verified WebID, a URI identifying an agent | Verify control before linking. A WebID string alone proves nothing. |
| Authorization | One effective policy per resource, projected into the supported external model | Reject grants that cannot be represented safely. Never silently expand access. |
| Sessions, secrets, queues and caches | Private operational storage | Excluded from the Pod surface. |

This is a candidate interoperability subset. Publishing a Markdown file at a URL alone establishes no Solid compatibility.

## Which system owns writes?

| Candidate | Benefit | Test that could rule it out |
| --- | --- | --- |
| Embed or bundle an existing Solid server | Reuse protocol handling and external-client behavior | Cannot recover data and policies without a second, independently managed installation |
| Use a Solid adapter over Sketos resources | One revision and access model across apps | Required operations or policy semantics cannot be implemented faithfully with reasonable effort |
| Let a user connect an external Pod | Useful to households with existing data | Unavailable provider blocks local setup or causes silent divergence |

For each collection choose one source of truth and define behavior when it is unavailable. An external Pod can be optional. Maintaining two writable copies requires a separate synchronization and conflict design.

## Proposed first client exchange

Test the [Solid Protocol 0.11.0 draft](https://solidproject.org/TR/2024/protocol-20240512) and [Solid-OIDC 0.1.0](https://solidproject.org/TR/2022/oidc-20220328) as an explicit experimental profile. Use a separately maintained client and a controlled HTTPS origin. Record the exact client, issuer, versions, authentication flow and supported metadata and policy operations. Compare observations against [Community Solid Server](https://github.com/CommunitySolidServer/CommunitySolidServer) as a reference implementation. A reference server alone cannot prove the Sketos implementation interoperates.

1. Link Alex's verified external identity to a local principal. Authorize the client independently for a private test collection. Bea has a separate read-only grant to one note. A client that cannot be identified to the required level gets no delegated write access.
2. Read the note at an opaque, rename-stable URL such as `https://home.example.org/alex/notes/7f3`. Return the Markdown bytes and a strong revision validator. Do not put user-entered titles or payload hashes in the URL.
3. Require a specific current validator for an update. As Alex, try a conditional PUT after another editor has changed the note. Expect [412 Precondition Failed](https://www.rfc-editor.org/rfc/rfc9110.html#section-13.1.1) on a stale validator. A missing required condition gets [428 Precondition Required](https://www.rfc-editor.org/rfc/rfc6585.html#section-3). Retain the draft on the client. If this restriction conflicts with a target profile, report it as an interoperability limitation.
4. Retry against the current revision after review. Verify the new bytes in Notes. As Bea, repeat the write and a private attachment request. Refuse these operations before returning any validator or other protected information. Check discovery, container listings, descriptions and cached responses for leaks.
5. Revoke the app's grant and repeat with an existing session. Reauthenticate after a restore and reject validators from the former generation. These actions use the same [publication and access contract](resource-contract.md) as a local edit.

Keep external policy editing disabled in the first experiment. Compare WAC inheritance and ACP client restrictions against the local model. Publish a per-operation compatibility table, including rejected writes and unsupported conditions. If a client needs broader policy access to function, that is a failed trial.

## Tests before choosing an implementation

1. Record the exact specification versions, client name and version, host build and supported operations. Use synthetic identities on a controlled HTTPS origin.
2. From an independent client, authenticate, discover the permitted container, read a note and fetch its validator. Verify a second user's private items and metadata remain hidden.
3. Edit through Sketos, then submit the client's stale conditional edit. Preserve the newer content. Refresh and confirm an authorized edit appears in the built-in app without an import.
4. Revoke the client's grant during a session. Repeat content, listing, metadata and attachment reads. Deny access consistently while preserving the person's unrelated grants.
5. Restore offline. Verify local ownership and contents before reconnecting. Reconnect on the original origin and repeat the external tests. Then simulate losing that domain.

**Hard limit.** Ownership of a local ID cannot guarantee control of a former HTTPS domain. Plan migration of resource references and identity bindings separately. Never reassign an old identity to a new hostname solely because paths match. Make consequences visible before enabling a hosted address.

## References to evaluate

The [Solid Protocol report](https://solidproject.org/TR/2024/protocol-20240512) and [Solid-OIDC](https://solidproject.org/TR/2022/oidc-20220328) are starting points. Compare [Web Access Control](https://solidproject.org/TR/2024/wac-20240512) and [Access Control Policy](https://solidproject.org/TR/2022/acp-20220518) against the same cases, including inherited access and client-specific restrictions. These documents have differing maturity. Check the [publication index](https://solidproject.org/TR/) and pin the profile used in each test report.
