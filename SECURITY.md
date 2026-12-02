# Reporting a security concern

Send suspected vulnerabilities privately to the maintainers through GitHub. Include the Dock revision, operating system, affected command or port, the observed behavior and its impact. Use fictional data in any example. Keep actor keys, dashboard tokens, workstation originals and private inventories out of reports. [Report a vulnerability](https://github.com/paudley/the_dock/security/advisories/new)

We review reports against the current development branch. Refer to a commit when reporting a finding. Maintainers can coordinate an upstream report when a dependency is affected. [Security advisories](https://github.com/paudley/the_dock/security/advisories)

## Security boundaries in the example

- **Local operator.** One operator controls the run directory and can play every role. The port servers bind to loopback. Treat a generated run as private, including after its servers stop.
- **Package integrity.** The receiving host checks signatures, release bindings and history. Actor authority and jurisdiction are checked when a command runs. A signed declaration can still contain an inaccurate weight.
- **Website views.** A token selects an actor’s view. The server filters state and event-stream responses before serialization. Report an unintended disclosure with the viewer role, port and affected field.
- **Restricted inventories.** The current implementation keeps originals at shipper workstations and records signed customs holds when the travelling inventory cannot be opened. The public commitment identifies the revision. The teaching credentials and fixtures are intended for local simulation. [Inventory model](docs/inventories.md)

Use a public issue for an ordinary simulation or documentation bug once you have removed sensitive material. [Issue tracker](https://github.com/paudley/the_dock/issues)
