`tinyasr` is a copy of `src`, `include`, `Cargo.toml` and `LICENSE` (Apache-2.0) from
https://github.com/dkaraush/tinyasr at commit 388ffb2eb7d3ba39d9c6b39272f2d6a47b1dc454.

One change, in `src/file.rs`: recognizing live, it keeps the last second of silence before speech instead of dropping it,
which could cut off the start of the first word.

It is vendored because the published crate (0.1.0) has API version 9 and the current model packs require 10,
and because a git dependency would clone more than 1 GB of repository. Once a release with `version() >= 10` is on
crates.io, this folder can be replaced with a normal dependency.
