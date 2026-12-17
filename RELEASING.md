# Releasing

## Release verification

Run the [oracle workflow](https://github.com/moradology/jxlite/actions/workflows/oracle.yml)
on the release commit before tagging. The **Verify release candidate** job must
pass on that commit and on its `v*` tag. That job checks the oracle result and
runs `cargo publish --dry-run`. It does not publish.
