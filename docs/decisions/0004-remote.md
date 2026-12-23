# ADR 0004 · Keep remote connectivity optional

**Status** · Accepted product direction, recorded 2026-12-11 from the project brief. Transport and commercial terms remain open.

## Context

R2 and R8 require owner-controlled access and recovery even if a connectivity provider disappears. Some homes cannot accept inbound connections. Some owners already have DNS and a suitable network route. Others want help getting an address.

## Decision

Keep local identity, storage, administration, export and recovery usable independently of managed connectivity. Support owner-managed DNS and allow an optional managed service. Changing the provider must not require reimporting data or replacing household accounts.

## Alternatives and consequences

A required cloud account simplifies centralized provisioning but creates an external dependency during setup and recovery. A direct inbound route alone excludes some networks. Multiple access modes increase the support and test burden, and a domain change can break links or external identities even when local data survives.

No service domain, tunnel vendor, TLS termination model or price is implied. The proposed [connection modes](../connectivity.md) need independent security review.

## Validation and review

Block the managed endpoint and disconnect the WAN. Verify local use and recovery. Restore connectivity using an owner-controlled address. Confirm old credentials grant no access and identify external references that require migration. Reject a design that makes continued payment necessary to reach local data.
