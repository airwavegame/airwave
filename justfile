git-head := `git rev-parse --short=7 HEAD`
build-date := `TZ=America/New_York date +%Y.%m.%d`
# Compiled into the launcher and server via `option_env!("AIRWAVE_VERSION")`.
export AIRWAVE_VERSION := build-date + " (" + git-head + ")"

fetch-assets:
    # Fetch model.
    wget https://alphacephei.com/vosk/models/vosk-model-small-en-us-0.15.zip -O assets/vosk.zip
    rm -rf assets/vosk-model-small-en-us-0.15 assets/vosk
    cd assets/ && unzip vosk.zip && mv vosk-model-small-en-us-0.15 vosk
    rm -rf assets/vosk.zip
    # Fetch libraries.
    rm -rf client/lib
    mkdir -p client/lib/windows client/lib/linux client/lib/macos
    wget https://github.com/alphacep/vosk-api/releases/download/v0.3.45/vosk-win64-0.3.45.zip -O client/lib/vosk-win64.zip
    wget https://github.com/alphacep/vosk-api/releases/download/v0.3.45/vosk-linux-x86_64-0.3.45.zip -O client/lib/vosk-linux-x86_64.zip
    # No osx build for 0.3.45; 0.3.42 is the newest (universal x86_64 + arm64).
    wget https://github.com/alphacep/vosk-api/releases/download/v0.3.42/vosk-osx-0.3.42.zip -O client/lib/vosk-osx.zip
    cd client/lib && unzip -o -j vosk-win64.zip -d windows && unzip -o -j vosk-linux-x86_64.zip -d linux && unzip -o -j vosk-osx.zip -d macos
    rm -f client/lib/vosk-win64.zip client/lib/vosk-linux-x86_64.zip client/lib/vosk-osx.zip

fetch-assets-curl:
    # Fetch model.
    curl -L -o assets/vosk.zip https://alphacephei.com/vosk/models/vosk-model-small-en-us-0.15.zip
    rm -rf assets/vosk-model-small-en-us-0.15 assets/vosk
    cd assets/ && unzip vosk.zip && mv vosk-model-small-en-us-0.15 vosk
    rm -rf assets/vosk.zip
    # Fetch libraries.
    rm -rf client/lib
    mkdir -p client/lib/windows client/lib/linux client/lib/macos
    curl -L -o client/lib/vosk-win64.zip https://github.com/alphacep/vosk-api/releases/download/v0.3.45/vosk-win64-0.3.45.zip
    curl -L -o client/lib/vosk-linux-x86_64.zip https://github.com/alphacep/vosk-api/releases/download/v0.3.45/vosk-linux-x86_64-0.3.45.zip
    # No osx build for 0.3.45; 0.3.42 is the newest (universal x86_64 + arm64).
    curl -L -o client/lib/vosk-osx.zip https://github.com/alphacep/vosk-api/releases/download/v0.3.42/vosk-osx-0.3.42.zip
    cd client/lib && unzip -o -j vosk-win64.zip -d windows && unzip -o -j vosk-linux-x86_64.zip -d linux && unzip -o -j vosk-osx.zip -d macos
    rm -f client/lib/vosk-win64.zip client/lib/vosk-linux-x86_64.zip client/lib/vosk-osx.zip

debug-build:
    cargo dbuild
    cargo dbuild --bin airwave
    cargo dbuild --bin airwave_server
    cargo dbuild --bin airwave_client

release-build:
    cargo dbuild --release
    cargo dbuild --release --bin airwave
    cargo dbuild --release --bin airwave_server
    cargo dbuild --release --bin airwave_client

build-linux-gnu:
    cargo build --release --target x86_64-unknown-linux-gnu

build-windows-msvc:
    cargo xwin build --release --target x86_64-pc-windows-msvc

build-macos-darwin:
    cargo build --release --target aarch64-apple-darwin

prepare-release:
    # Create dist dirs.
    mkdir -p dist/airwave-windows-msvc
    mkdir -p dist/airwave-linux-gnu
    mkdir -p dist/airwave-macos-darwin
    mkdir -p dist/release
    mkdir -p dist/shared/assets
    # Copy assets into shared.
    cp -r assets/prompts dist/shared/assets
    cp -r assets/*.airport.json dist/shared/assets
    cp -r assets/vosk dist/shared/assets
    cp -r .env.example dist/shared/.env
    cp -r config.example.toml dist/shared/config.toml
    cp -r LICENSE dist/shared
    cp -r VOSK_LICENSE dist/shared
    echo "{{ AIRWAVE_VERSION }}" > dist/shared/VERSION.txt
    # Copy shared assets into bundle dirs.
    cp -r dist/shared/* dist/airwave-windows-msvc
    cp -r dist/shared/* dist/airwave-linux-gnu
    cp -r dist/shared/* dist/airwave-macos-darwin
    # Copy dot-assets (.env) into bundle dirs.
    cp dist/shared/.env dist/airwave-windows-msvc/
    cp dist/shared/.env dist/airwave-linux-gnu/
    cp dist/shared/.env dist/airwave-macos-darwin/

clean-linux-gnu:
    rm -rf dist/airwave-linux-gnu

clean-windows-msvc:
    rm -rf dist/airwave-windows-msvc

clean-macos-darwin:
    rm -rf dist/airwave-macos-darwin

bundle-linux-gnu: build-linux-gnu clean-linux-gnu prepare-release
    cp target/x86_64-unknown-linux-gnu/release/airwave dist/airwave-linux-gnu/
    cp target/x86_64-unknown-linux-gnu/release/airwave_client dist/airwave-linux-gnu/
    cp target/x86_64-unknown-linux-gnu/release/airwave_server dist/airwave-linux-gnu/
    cp client/lib/linux/libvosk.so dist/airwave-linux-gnu/
    rm -rf dist/release/airwave-x86_64-unknown-linux-gnu.tar.gz
    cd dist && tar -czf release/airwave-x86_64-unknown-linux-gnu.tar.gz airwave-linux-gnu/

bundle-windows-msvc: build-windows-msvc clean-windows-msvc prepare-release
    cp target/x86_64-pc-windows-msvc/release/airwave.exe dist/airwave-windows-msvc/
    cp target/x86_64-pc-windows-msvc/release/airwave_client.exe dist/airwave-windows-msvc/
    cp target/x86_64-pc-windows-msvc/release/airwave_server.exe dist/airwave-windows-msvc/
    cp client/lib/windows/*.dll dist/airwave-windows-msvc/
    rm -rf dist/release/airwave-x86_64-pc-windows-msvc.zip
    cd dist && zip -r release/airwave-x86_64-pc-windows-msvc.zip airwave-windows-msvc/

bundle-macos-darwin: build-macos-darwin clean-macos-darwin prepare-release
    cp target/aarch64-apple-darwin/release/airwave dist/airwave-macos-darwin/
    cp target/aarch64-apple-darwin/release/airwave_client dist/airwave-macos-darwin/
    cp target/aarch64-apple-darwin/release/airwave_server dist/airwave-macos-darwin/
    cp client/lib/macos/libvosk.dylib dist/airwave-macos-darwin/
    rm -rf dist/release/airwave-aarch64-apple-darwin.tar.gz
    cd dist && tar -czf release/airwave-aarch64-apple-darwin.tar.gz airwave-macos-darwin/

bundle-all:
    just bundle-linux-gnu
    just bundle-windows-msvc

publish-linux-gnu: bundle-linux-gnu
    butler push dist/release/airwave-x86_64-unknown-linux-gnu.tar.gz thedevbird/airwave:linux-gnu --userversion "{{ AIRWAVE_VERSION }}"

publish-windows-msvc: bundle-windows-msvc
    butler push dist/release/airwave-x86_64-pc-windows-msvc.zip thedevbird/airwave:windows-msvc --userversion "{{ AIRWAVE_VERSION }}"

publish-macos-darwin: bundle-macos-darwin
    butler push dist/release/airwave-aarch64-apple-darwin.tar.gz thedevbird/airwave:aarch64-apple-darwin --userversion "{{ AIRWAVE_VERSION }}"

publish-all:
    just publish-linux-gnu
    just publish-windows-msvc

# Delete target-dir artifacts not used by debug-build, dtest, clippy (Zed's rust-analyzer) or bundle-all.
# Dry run unless `just prune --delete`. Needs ~/.local/bin/cargo-prune. Keep in sync with how you build.
prune *args:
    cargo prune {{ args }} \
        "dbuild" "dbuild --bin airwave" "dbuild --bin airwave_server" "dbuild --bin airwave_client" \
        "dbuild --bin compile-maps" "dtest --no-run" "clippy --workspace --all-targets" \
        "build --release --target x86_64-unknown-linux-gnu" \
        "xwin build --release --target x86_64-pc-windows-msvc"
