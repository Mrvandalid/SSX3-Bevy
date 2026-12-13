# A signalling server of your own (Azure)

Online play ([online.md](online.md)) needs a signalling server: the place where the games meet and are introduced to each other before they talk directly. **Host a game** runs one inside the host's game, which means the host forwards TCP 3536 on their router. A server on the internet removes that: every game connects out to it, so nobody forwards a port. It carries only the introductions (who is in which room, the WebRTC offers), never the game, so the smallest machine is plenty.

This page runs `ssx3-signal` (`crates/ssx3-online/src/bin/signal.rs`) on **Azure Container Apps**, whose free monthly allowance covers a few evenings of play, and which gives it an HTTPS address, so the game reaches it at `wss://…`.

## 1. The image

`tools/signal/Dockerfile` builds the server from the repository: `Cargo.toml`, `Cargo.lock` and `crates/` only (`.dockerignore` keeps everything else, the ISOs, `extracted/` and the build output, out of the build).

**On GitHub** (no Docker needed): the workflow **signal-image** (Actions tab, *Run workflow*) builds it and pushes `ghcr.io/mrvandalid/ssx3-signal:latest` (and `:<commit>`). A new package on the GitHub Container Registry is private: make it public (the package's *Package settings*, *Change visibility*) so Azure can pull it without a password. It holds the server alone, nothing of the game.

**Locally** (Docker Desktop), to try it first:

```
docker build -f tools/signal/Dockerfile -t ssx3-signal .
docker run --rm -p 3536:3536 ssx3-signal
```

and point a game at `ws://127.0.0.1:3536` (below).

## 2. Azure Container Apps

With the Azure CLI (`az`), in PowerShell or any shell (each command one line; the image is this repository's, `ghcr.io/mrvandalid/ssx3-signal`: a fork's is its owner's, in lower case), once:

```
az login
az extension add --name containerapp --upgrade
az provider register --namespace Microsoft.App
az group create --name ssx3 --location northeurope
az containerapp env create --name ssx3-env --resource-group ssx3 --location northeurope --logs-destination none
```

Then the app:

```
az containerapp create --name ssx3-signal --resource-group ssx3 --environment ssx3-env --image ghcr.io/mrvandalid/ssx3-signal:latest --ingress external --target-port 3536 --min-replicas 0 --max-replicas 1 --cpu 0.25 --memory 0.5Gi
az containerapp show --name ssx3-signal --resource-group ssx3 --query properties.configuration.ingress.fqdn -o tsv
```

The last line prints its address (`ssx3-signal.<something>.northeurope.azurecontainerapps.io`).

- **`--max-replicas 1` matters:** a room lives in one server's memory; two copies would split the players between them.
- `--min-replicas 0` lets it sleep when nobody is connected (nothing to pay then); the first connection after a quiet spell wakes it in a few seconds, which the game rides out by retrying. `--min-replicas 1` keeps it awake, at the cost of the idle time.
- `--logs-destination none`: no Log Analytics workspace (which bills by the log data). `az containerapp logs show --name ssx3-signal --resource-group ssx3 --follow` still shows the server's output (`peer joined`, `peer left`) live.
- The connection stays open through Azure's front door: the game's signalling sends a keep-alive every 10 s (Matchbox's default).

A new image later: run the workflow again, then `az containerapp update --name ssx3-signal --resource-group ssx3 --image ghcr.io/mrvandalid/ssx3-signal:COMMIT` (COMMIT the full commit hash the workflow built, so Azure sees a new image).

Everything at once goes with `az group delete --name ssx3`.

## 3. The game

Each player, once: F1 → **Online** → *Advanced* → **Signalling server**: `wss://<the address above>` (no port: HTTPS's). It is kept in the settings file.

- **Host a game** then hosts through that server (the tab says "nobody forwards a port"), and **Code for your friends** names it: `XK4P@wss://ssx3-signal.….azurecontainerapps.io`.
- A friend who types that code with **Join a game** needs nothing else set: the code names the server.
- Back to hosting on this PC: empty the **Signalling server** row (or set `ws://127.0.0.1:3536`).

The players still connect directly to each other (STUN, [online.md](online.md#playing-over-the-internet)); a pair whose routers refuse that needs a TURN relay, which this server is not.

## Status

Written 2026-12-13. Checked here: the build from the trimmed context (`cargo build --locked -p ssx3-online --features server --bin ssx3-signal` from `Cargo.toml`, `Cargo.lock` and `crates/` alone), the join and share codes' `wss://` forms (`ssx3_mods::online` tests, the Online tab's). Not yet checked: the image on Azure, and the game's `wss://` connection to it (the client's TLS is `async-tungstenite`'s `async-tls`, rustls with built-in root certificates; the online tests stay on 127.0.0.1).
