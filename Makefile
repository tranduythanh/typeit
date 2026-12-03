.PHONY: build install test
.DEFAULT_GOAL := build

APP_DIR ?= /Applications
export CARGO_TARGET_DIR ?= /private/tmp/plain-writer-build

build:
	./scripts/build.sh

install: build
	mkdir -p "$(APP_DIR)/typeit.app"
	# rsync replaces files by rename so a running editor keeps its executable intact.
	rsync -a --delete output/typeit.app/ "$(APP_DIR)/typeit.app/"
	codesign --verify --deep --strict "$(APP_DIR)/typeit.app"
	/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$(APP_DIR)/typeit.app"
	@printf 'Installed %s/typeit.app\nReopen typeit to use the new version.\n' "$(APP_DIR)"

test:
	PATH="$(HOME)/.cargo/bin:$$PATH" cargo test --locked
	PATH="$(HOME)/.cargo/bin:$$PATH" cargo run --locked --example check_spacing
	PATH="$(HOME)/.cargo/bin:$$PATH" cargo run --locked --example check_markdown
