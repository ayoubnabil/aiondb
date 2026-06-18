# AionDB Install Notes

## Install a Released Binary

Install the latest released `aiondb` binary (linux x86_64, linux aarch64, or
macos arm64) into `~/.local/bin`:

```bash
curl -fsSL https://raw.githubusercontent.com/ayoubnabil/aiondb/main/packaging/install.sh | sh
```

The installer detects the OS and CPU architecture, downloads
`aiondb-<version>-<os>-<arch>.tar.gz` from GitHub Releases, verifies the
matching `.sha256` checksum, and copies the `aiondb` binary into the install
directory. It never uses sudo and never writes outside the install directory
and a temporary directory.

Environment overrides:

```bash
# Install a specific release tag instead of the latest release.
curl -fsSL https://raw.githubusercontent.com/ayoubnabil/aiondb/main/packaging/install.sh | AIONDB_VERSION=v0.5.0 sh

# Install into a different directory (must be writable without sudo).
curl -fsSL https://raw.githubusercontent.com/ayoubnabil/aiondb/main/packaging/install.sh | AIONDB_INSTALL_DIR="$HOME/bin" sh
```

To review the script before running it:

```bash
curl -fsSLO https://raw.githubusercontent.com/ayoubnabil/aiondb/main/packaging/install.sh
less install.sh
sh install.sh v0.5.0
```

To verify a release archive manually instead:

```bash
curl -fsSLO https://github.com/ayoubnabil/aiondb/releases/download/v0.5.0/aiondb-0.5.0-linux-x86_64.tar.gz
curl -fsSLO https://github.com/ayoubnabil/aiondb/releases/download/v0.5.0/aiondb-0.5.0-linux-x86_64.tar.gz.sha256
sha256sum -c aiondb-0.5.0-linux-x86_64.tar.gz.sha256
tar -xzf aiondb-0.5.0-linux-x86_64.tar.gz
```

First run after installing:

```bash
export AIONDB_BOOTSTRAP_USER=admin
export AIONDB_BOOTSTRAP_PASSWORD='ReplaceWithLongUniquePassword42!'
aiondb --ephemeral
```

## Docker Compose Without a Checkout

`docker-compose.yml` is self-contained: it pulls prebuilt images from GHCR and
has no build context, so it works without cloning the repository.

```bash
curl -fsSLO https://raw.githubusercontent.com/ayoubnabil/aiondb/main/docker-compose.yml
AIONDB_BOOTSTRAP_USER=admin \
AIONDB_BOOTSTRAP_PASSWORD='ReplaceWithLongUniquePassword42!' \
AIONDB_STUDIO_DATABASE_URL='postgres://admin:ReplaceWithLongUniquePassword42!@aiondb:5432/default?sslmode=disable' \
docker compose up -d
```

`AIONDB_STUDIO_DATABASE_URL` must be set even when the Studio service is not
started: the compose file fails closed on all required variables at parse
time, before profiles are applied.

Connect from a terminal:

```bash
PGPASSWORD='ReplaceWithLongUniquePassword42!' \
psql "host=127.0.0.1 port=5432 dbname=default user=admin sslmode=disable"
```

To include the AionDB Studio dashboard (`studio` profile), also provide the
Studio DSN built from the same bootstrap credentials:

```bash
AIONDB_BOOTSTRAP_USER=admin \
AIONDB_BOOTSTRAP_PASSWORD='ReplaceWithLongUniquePassword42!' \
AIONDB_STUDIO_DATABASE_URL='postgres://admin:ReplaceWithLongUniquePassword42!@aiondb:5432/default?sslmode=disable' \
docker compose --profile studio up -d
```

Studio is then available at `http://127.0.0.1:8082`.

Set `AIONDB_IMAGE` and `AIONDB_STUDIO_IMAGE` to a release tag (for example
`ghcr.io/ayoubnabil/aiondb:v0.5.0`) instead of the default `main` tag to pin a
release. Stop with `docker compose down`; add `-v` to delete the data volume.

If the image pull is denied, the GHCR package is not public (or you are
rate-limited); authenticate with `docker login ghcr.io`.

## Local Package Archive

These notes apply to the local archive produced by `make package-local`.

### Inspect the Artifact

```bash
tar -tzf aiondb-local-<os>-<arch>.tar.gz
sha256sum -c aiondb-local-<os>-<arch>.tar.gz.sha256
```

If the archive came from `make release-local`, verify the whole artifact bundle
first:

```bash
sha256sum -c SHA256SUMS
```

From a source checkout, the same bundle can be checked with the stricter
release verifier:

```bash
make release-verify RELEASE_VERIFY_DIR=/path/to/aiondb-local-<os>-<arch>
```

If `aiondb-local-<os>-<arch>.manifest.json` is available, inspect the release
metadata:

```bash
python3 -m json.tool aiondb-local-<os>-<arch>.manifest.json
```

If `aiondb-local-<os>-<arch>.dependencies.json` is available, inspect the
dependency inventory generated from `Cargo.lock`:

```bash
python3 -m json.tool aiondb-local-<os>-<arch>.dependencies.json
```

If `aiondb-local-<os>-<arch>.spdx.json` is available, inspect the SPDX SBOM
generated from `Cargo.lock`:

```bash
python3 -m json.tool aiondb-local-<os>-<arch>.spdx.json
```

If `aiondb-local-<os>-<arch>.files.sha256` is available, verify extracted
contents:

```bash
mkdir -p verify
tar -xzf aiondb-local-<os>-<arch>.tar.gz -C verify
cd verify
sha256sum -c ../aiondb-local-<os>-<arch>.files.sha256
```

### Run Locally

```bash
export AIONDB_BOOTSTRAP_USER=admin
export AIONDB_BOOTSTRAP_PASSWORD='ReplaceWithLongUniquePassword42!'
./aiondb/aiondb --ephemeral
```

In another shell:

```bash
PGPASSWORD="$AIONDB_BOOTSTRAP_PASSWORD" \
psql "host=127.0.0.1 port=5432 dbname=default user=$AIONDB_BOOTSTRAP_USER sslmode=disable" \
  -f aiondb/integrations/psql-smoke.sql
```

## systemd Evaluation

Review the service and environment template before installing them:

```bash
less aiondb/packaging/systemd/aiondb.service
less aiondb/packaging/systemd/aiondb.env.example
```

For a Linux service evaluation:

1. create an `aiondb` system user and group;
2. create `/var/lib/aiondb/data`;
3. copy `aiondb` to `/usr/local/bin/aiondb`;
4. copy `aiondb/packaging/systemd/aiondb.service` to `/etc/systemd/system/aiondb.service`;
5. copy `aiondb/packaging/systemd/aiondb.env.example` to `/etc/aiondb/aiondb.env`;
6. replace placeholders and restrict `/etc/aiondb/aiondb.env` permissions;
7. install TLS files if `AIONDB_PGWIRE_TLS_MODE=require`;
8. run `aiondb doctor --data-dir /var/lib/aiondb/data` before upgrades.

The packaged systemd profile is conservative by default: pgwire and
observability bind to loopback, TLS is required in the environment template,
and the unencrypted-storage override is commented out.

## Kubernetes Evaluation

Review the single-node Kubernetes profile before applying it:

```bash
less aiondb/packaging/kubernetes/aiondb.yaml
less aiondb/packaging/kubernetes/aiondb-production.yaml
```

For a local cluster evaluation:

1. review the image tag, or build and load `aiondb:local` if you are testing unpublished local changes;
2. replace `CHANGE_ME_BEFORE_EVALUATION` in the Secret template;
3. review the storage request and class defaults;
4. apply `aiondb/packaging/kubernetes/aiondb.yaml`;
5. connect through the `aiondb` Service on pgwire port `5432`.

The Service publishes only pgwire. Readiness and liveness probes use `/readyz`
and `/livez` on the pod observability port, which is not exposed as a Service.
For a production-like single-node deployment, start from
`aiondb/packaging/kubernetes/aiondb-production.yaml` instead. It requires
bootstrap placeholders to be replaced, TLS PEM material to be mounted from a
Secret, and keeps the unencrypted-storage override disabled.
