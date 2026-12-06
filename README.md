<img src="assets/icon.png" width="48" height="48" alt="">

# blox2007-rustlava

Simple June 2007 Roblox site recreation to see if Gemini 4 Neon and Gemini 4 Hydrogen could build a decent June 2007 Roblox site recreation. Built with [laravel-rust](https://crates.io/crates/laravel-rust) and [OpenRBX](https://github.com/OpenRBX-org/OpenRBX) (patched via `./patches/setup-openrbx.sh`) for the client. PRs and issues are welcome.

## Screenshots

![Home](assets/screenshots/home.png)
![My ROBLOX](assets/screenshots/user.png)
![Games](assets/screenshots/games.png)
![Catalog](assets/screenshots/catalog.png)

## Setup

```sh
cp .env.example .env
```

Set `APP_URL`, `SERVER_HOST`, and `ROBLOX_ADMIN_PASSWORD` in `.env` if needed.

### OpenRBX (`Roblox` + `WebService`)

```sh
./patches/setup-openrbx.sh
cmake -S OpenRBX -B OpenRBX/build -G Ninja -DCMAKE_BUILD_TYPE=RelWithDebInfo
cmake --build OpenRBX/build --target roblox webservice -j"$(nproc)"
```

Run `WebService` with a 2007 `content/` directory and your `APP_URL`:

```sh
./OpenRBX/build/WebService --host 127.0.0.1 --port 64989 --base-url http://127.0.0.1:8000 --content /path/to/content
```

Windows cross-compilation toolchain is in `docker/windows-openrbx/`.

### Launcher

```sh
./launcher/build.sh storage/app/install
```

Put packaged clients (`Blox2007Client-linux.tar.gz`, `Blox2007Client-windows.zip`) in `storage/app/install/`.

### Run

```sh
cargo run -- key:generate
cargo run -- migrate
cargo run -- db:seed
cargo run -- serve
```

## License

[GPL-3.0](LICENSE.md)
