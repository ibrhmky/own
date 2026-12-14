# Signing

One free route exists; the rest cost money. Nothing here can be finished by an
agent alone, because every route is bound to an identity the agent cannot hold.

## SignPath — free, recommended

Signing happens on SignPath's infrastructure with an OV certificate issued to
the SignPath Foundation, private key in their HSM. Repo requirements: OSI licence
(MIT here), public repository, active development, no dual licensing.

1. Push the repo public.
2. Create a SignPath account, apply at <https://signpath.org> ("Apply for free
   code signing") with the repo URL, download page and a short description.
3. On approval, create a project `own` and a signing policy `release-signing`.
4. Put the org id into `.github/workflows/sign.yml`, add the API token as the
   `SIGNPATH_API_TOKEN` secret, run the workflow.
5. The signed binaries come back as a workflow artifact; the installer payload is
   then built from those, because appending the payload afterwards would break
   the signature of `own-setup.exe`.

Prepared already: `.github/workflows/sign.yml` and
`.signpath/artifact-configuration.xml`. Caveat: artifact size limits for a 1 GB
setup exe are untested — sign the five small binaries first, and keep the setup
exe unsigned if it is refused.

## Certum Open Source — about €49, not free

Cheapest fallback. Individuals only, requires a publicly identifiable OSS
project and identity verification (automatic, registration point, notary, or ID
photos). Cloud option keeps the key server-side; the €69 variant ships a card
and reader.

## Azure Trusted Signing (Artifact Signing) — $9.99/mo

Needs an Azure subscription; individuals only from the US or Canada. Scriptable
through `signtool` / the Azure API, no hardware.

## What stays true regardless

Unsigned binaries still work; `run.cmd` clears the Mark-of-the-Web and README
publishes `SHA256SUMS.txt`. A self-signed certificate does not satisfy
SmartScreen unless the user installs it.
