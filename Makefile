CSV := https://images.dhan.co/api-data/api-scrip-master.csv

check:
	cargo fmt --check
	cargo clippy --all-targets -- -D warnings
	cargo test
	RUSTDOCFLAGS="-D warnings" cargo doc --no-deps

bench:
	cargo bench --bench http

smoke:
	cargo run -q --example get -- https://test.deribit.com/api/v2/public/get_time
	cargo run -q --example get -- --head $(CSV) > /tmp/async_http.ours
	curl -sI $(CSV) | tr -d '\r' | awk 'tolower($$1) == "content-length:" { print $$2 }' > /tmp/async_http.curl
	diff /tmp/async_http.ours /tmp/async_http.curl && echo content-length matches curl

.PHONY: check bench smoke
