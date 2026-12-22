# 0017. Open-source, local-first desktop product

- **Status:** **Accepted** by the project owner, 2026-12-22; the license in decision 1 is changed by [0023](0023-apache-license.md)
- **Date:** 2026-12-22
- **Deciders:** project owner, on an agent's recommendation
- **Supersedes:** 0003, 0004, 0016; the web, mobile and HTTP API parts of 0001 and 0012

## Context

Version 0.2.0 needs Docker, passwords in `.env`, a manual migration, a created account and a separately started runner before a person can submit a task. After that the agent still cannot open their repository. A stranger who finds the project cannot get value from it.

On 2026-12-22 the owner decided that DevFlow is an open-source project.

## Decision

1. DevFlow is a desktop app and a command line tool, MIT licensed. Both run the same engine inside their own process.
2. Everything runs on the user's computer. There is no DevFlow server, account, sign-in or telemetry. The only network traffic is to the model provider the user chose, to Git remotes when the user asks, and to the update feed when the user turns updates on.
3. Windows, macOS and Linux are supported. The web app and the mobile builds are dropped.
4. The engine is a library with no user interface in it, so another project can build on it. DevFlow holds no code, switch or placeholder for other projects.

## Alternatives considered

- **Self-hosted server.** Keeps PostgreSQL, accounts and the web app, and suits teams. Every user must run Docker, which is the barrier we are removing.
- **Hosted service.** Easiest to start using, but someone must pay for it and hold other people's code and keys.

## Consequences

- Accounts, sessions, access tokens, workspaces, roles and database roles are removed rather than ported.
- No team features. Two people share work through Git, as they do today.
- Work stops while the app is closed. A stopped task can be continued.
- Installers need signing certificates, which cost money and belong to the owner ([M6](../milestones/M6-release.md)).

## Verification

A person with Git and an API key goes from the download page to a reviewed change in their own repository without opening a terminal ([PRD](../../PRD.md), acceptance 1).
