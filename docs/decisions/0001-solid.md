# ADR 0001 · Design for Solid interoperability from the beginning

**Status** · Accepted product direction, recorded 2026-12-11 from the project brief. The implementation is open.

## Context

R4 and R7 require consistent permissions and useful access from independent clients. Retrofitting portable identifiers and policy semantics once several apps already own separate copies would be expensive.

## Decision

Include ownership, stable identity, external resource addressing, policy mapping and restoration in the first resource design. Verify the model using an independently maintained Solid client before expanding the built-in apps. Keep private operational state outside the shared data surface.

## Alternatives and consequences

- A late export plugin would be cheap initially. It would leave two-way edits and active access control untested.
- Storing every operational record in a Pod would force the data model of sessions, jobs and logs into an external protocol without a demonstrated user benefit.
- Designing the [interoperability boundary](../solid.md) early adds work to the first milestone and lets real client results shape the design while changes are affordable.

This decision selects no particular server, RDF database, identity provider or access-control specification. A standards claim must name the tested versions and operations.

## Validation and review

Run H2, H3 and H5 from the [household drill](../roadmap.md) with an independent client. If the authorization model cannot preserve a restriction, withhold the affected operation and review the mapping. Document limitations before broader claims.
