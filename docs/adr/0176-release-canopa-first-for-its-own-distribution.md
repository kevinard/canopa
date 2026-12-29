# 0176. Release Canopa first for its own distribution

Status: accepted

## Context

The desktop needs a base it is tested on, a way to reach users and a promise about
what an update may change. Canopa is also a distribution with its own package
manager (CPS), signed repositories and installer. Until now this repository only
described Arch packages.

## Decision

- **Canopa is the main target.** Its CPS recipes build a tagged commit of this
  repository, and Canopa's package repositories sign and deliver it. Recipes,
  signing and installation media live in their own repositories.
- **Arch is supported.** `packaging/arch/` stays in this repository and must build
  for every release. There is no pacman repository for now; users build the package.
- **Other distributions are best effort.** The Debian PAM file and libexec
  paths are kept, without a package.
- **Versions stay at 0.x** until the configuration and the D-Bus interfaces are
  stable. Every release has an entry in `CHANGELOG.md`.
- **Configuration keeps working.** A release that renames or removes a setting reads
  the old form, or converts it, for `config.kdl` files written for the release
  before it. The changelog names the change.
- **Print is Canopa's dialog by default**, with a way to turn it off. The default
  changes only after its dialogs can be used with a screen reader, the packages
  declare what printing needs, and a real printer has been tested.
- **Kevin owns releases** and holds the signing keys. This repository and its
  workflows never have access to them.

## Consequences

- Compatibility with Canopa's packages comes first when the two targets differ.
- Renaming a setting costs a conversion and its test.
- A CPS recipe must move the desktop and its compositor together, because they share
  a protocol version.
