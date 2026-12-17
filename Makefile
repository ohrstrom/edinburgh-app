SHELL := bash
.ONESHELL:
.SHELLFLAGS := -eu -o pipefail -c
.DELETE_ON_ERROR:
MAKEFLAGS += --warn-undefined-variables
MAKEFLAGS += --no-builtin-rules

# arguments for the app: make run ARGS="--addr host:port"
ARGS ?=


.PHONY: run
run:
	cargo run --release -- $(ARGS)

.PHONY: fmt
fmt:
	cargo fmt --all

.PHONY: clean
clean:
	cargo clean

.PHONY: clippy
clippy:
	cargo clippy \
	  --workspace \
	  --all-targets \
	  --features edinburgh-app-core/testing \
	  -- -D warnings

.PHONY: check
check:
	cargo check \
	  --workspace \
	  --all-targets \
	  --features edinburgh-app-core/testing

.PHONY: test
test:
	cargo test \
	  --workspace \
	  --features edinburgh-app-core/testing

# everything to run before a commit
.PHONY: verify
verify:
	cargo fmt --all -- --check
	$(MAKE) clippy
	$(MAKE) test

# pictures of the UI with a live ensemble, in target/render/pictures
.PHONY: render
render:
	devsupport/render/render.sh

.PHONY: build-release
build-release:
	cargo build \
	  --release \
	  --locked

# disk image in target/dist, see the script for signing
.PHONY: package-macos
package-macos:
	scripts/macos-bundle.sh

.PHONY: install
install:
	cargo install --locked --path .
