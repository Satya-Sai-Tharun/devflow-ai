# M7. After 1.0

**Not designed.** These are outlines, not tasks. Before building one, write its design, get the owner's approval, and write tasks like those in M1 to M6. Let what users ask for decide the order; this is a guess.

| Feature | Why | Decide first |
|---|---|---|
| **Commands in a container** | Closes the largest accepted risk ([T2](../THREAT_MODEL.md#3-threats)) | Docker and Podman or one of them; where the image comes from; network for package installs. The limits in [ADR 0009](../decisions/0009-tool-execution-sandbox.md) are a starting point |
| **Pull requests** | The way many teams accept work | The user's own Git login or a GitHub token; pushing always needs a press |
| **MCP servers** | Issues, documentation and databases as context | Which transports; how a server is trusted; every call asks at first. Branch `feature/21-mcp-schema-validation` holds argument checks |
| **Pictures in a prompt** | Interface bugs are easier to show than to describe | Limits, and which models accept them |
| **Applying part of a change** | Good work with one unwanted file | By file or by block; the checks no longer describe the result |
| **Better code search** | Large repositories | Measure on the evaluation set first. Text search may be enough |
| **Windows on ARM, Linux on ARM** | More computers | Whether CI can test them |

## Not planned

Accounts, a server, team features, model access through DevFlow, and automatic merging or deploying. If another project uses the engine and needs a change here, that change must also make sense for DevFlow alone.
