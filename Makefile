.PHONY: build run run-file run-stdin clean install test demo

# ── Build ─────────────────────────────────────────────────────────────────────

build:
	cargo build --release

dev:
	cargo build

# ── Run ───────────────────────────────────────────────────────────────────────

## Tail a specific file: make run-file FILE=app.log
run-file:
	./target/release/trace --file $(FILE)

## Pipe stdin: make run-stdin CMD="kubectl logs -f pod"
run-stdin:
	$(CMD) | ./target/release/trace

## Demo: generate fake logs and pipe them in
demo:
	@echo "Generating demo log stream..."
	@bash scripts/gen_logs.sh | ./target/release/trace

# ── Install ───────────────────────────────────────────────────────────────────

install: build
	sudo cp target/release/trace /usr/local/bin/trace
	@echo "Installed to /usr/local/bin/trace"

uninstall:
	sudo rm -f /usr/local/bin/trace

# ── Test ──────────────────────────────────────────────────────────────────────

test:
	cargo test

clippy:
	cargo clippy -- -D warnings

fmt:
	cargo fmt

# ── Clean ─────────────────────────────────────────────────────────────────────

clean:
	cargo clean
