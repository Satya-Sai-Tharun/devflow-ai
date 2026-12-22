# 0023. Apache License 2.0

- **Status:** **Accepted** by the project owner, 2026-12-22
- **Date:** 2026-12-22
- **Deciders:** project owner, on an agent's recommendation
- **Amends:** 0017, decision 1, which says MIT

## Context

DevFlow was published under the MIT License up to version 0.2.0. MIT says nothing about patents. A license is easiest to change before other people contribute.

## Decision

1. Everything after version 0.2.0 is under the Apache License 2.0.
2. Versions 0.1.0 and 0.2.0 stay under MIT. The license file in each tag applies to that version.
3. Contributions are accepted under the Apache License 2.0.

## Alternatives considered

- **Keep MIT.** Shorter and as permissive, but without an explicit patent grant.
- **AGPL-3.0.** Requires people who offer a changed version over a network to share the changes. Some companies do not allow it.

## Consequences

- Copies must include the license and the `NOTICE` file, and changed files must say that they were changed.
- Installers include `LICENSE` and `NOTICE` ([M6](../milestones/M6-release.md)).

## Verification

GitHub shows the license as Apache-2.0, and each package file names it.
