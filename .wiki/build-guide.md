# Cilo — Hướng dẫn cài công cụ & tự build local (Windows & Linux)

Tài liệu này giúp bạn tự compile & đóng gói **Cilo** ngay trên máy cá nhân mà không tốn hạn mức GitHub Actions.

---

## 1. Windows (x64)

### 1.1. Cài công cụ (chỉ làm 1 lần duy nhất)

Mở **PowerShell** bình thường:

```powershell
# 1) Cài công cụ build C/C++ (CMake, NASM, Strawberry Perl) và rustup
winget install --id Kitware.CMake -e --accept-package-agreements --accept-source-agreements
winget install --id NASM.NASM -e --accept-package-agreements --accept-source-agreements
winget install --id StrawberryPerl.StrawberryPerl -e --accept-package-agreements --accept-source-agreements
winget install --id Rustlang.Rustup -e --accept-package-agreements --accept-source-agreements

# (Tuỳ chọn) Nếu muốn đóng gói file cài đặt Cilo-Setup-x64.exe:
winget install --id JRSoftware.InnoSetup -e --accept-package-agreements --accept-source-agreements
```

Sau khi cài xong `rustup`, mở PowerShell mới và cài toolchain ổn định:

```powershell
rustup default stable
rustc --version
cargo --version
```

> **Lưu ý:** Cần có **Visual Studio Build Tools** (Desktop development with C++ / MSVC `link.exe`). Nếu chạy `cargo build` báo thiếu `link.exe`, hãy mở **Developer PowerShell for VS** hoặc cài Visual Studio Build Tools.

### 1.2. Build & cập nhật Cilo trên Windows

Mở **PowerShell** tại thư mục repo `J:\Cilo`:

```powershell
cd J:\Cilo

# Đưa Strawberry Perl lên đầu PATH để openssl-src không đụng perl của Git
$env:PATH = "C:\Strawberry\perl\bin;C:\Program Files\CMake\bin;C:\Program Files\NASM;$env:USERPROFILE\.cargo\bin;$env:PATH"
$env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS = "16"

# (Tuỳ chọn) Kiểm tra nhanh trước khi build release
cargo check
cargo test -p zalo-app
cargo clippy --bin cilo -- -D clippy::correctness -D clippy::let_underscore_future

# Build bản Release (.exe)
cargo build --release --bin cilo
```

- File chạy sau khi build: `J:\Cilo\target\release\cilo.exe`
- **Cập nhật đè vào bản Cilo đã cài sẵn** (nhớ thoát hẳn Cilo kể cả dưới khay hệ thống trước):
  ```powershell
  Copy-Item target\release\cilo.exe "$env:LOCALAPPDATA\Programs\Cilo\cilo.exe" -Force
  ```
- **Đóng gói Portable `.zip`:**
  ```powershell
  New-Item -ItemType Directory -Force dist\cilo-windows-x64 | Out-Null
  Copy-Item target\release\cilo.exe, assets\cilo.ico, assets\cilo.png dist\cilo-windows-x64\
  Compress-Archive -Path dist\cilo-windows-x64\* -DestinationPath dist\cilo-windows-x64.zip -Force
  ```
- **Đóng gói trình cài đặt `Cilo-Setup-x64.exe`** (cần Inno Setup 6):
  ```powershell
  & "C:\Program Files (x86)\Inno Setup 6\ISCC.exe" "/DMyAppVersion=1.0.0" "packaging\windows\cilo.iss"
  ```

---

## 2. Linux (Ubuntu / Debian / WSL2)

### 2.1. Cài thư viện hệ thống & Rust (1 lần duy nhất)

```bash
sudo apt-get update
sudo apt-get install -y \
  build-essential cmake pkg-config curl git \
  libvulkan-dev libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev \
  libxcb1-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev \
  libfontconfig1-dev libasound2-dev libopus-dev libdbus-1-dev libssl-dev \
  dpkg-dev fuse libfuse2

curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
source "$HOME/.cargo/env"
```

### 2.2. Build & đóng gói `.deb` / `.AppImage`

```bash
# Kiểm tra & test
cargo check
cargo test -p zalo-app
cargo clippy --bin cilo -- -D clippy::correctness -D clippy::let_underscore_future

# Build bản Release
CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 cargo build --release --bin cilo

# Đóng gói .deb (xuất ra thư mục dist/)
chmod +x scripts/package-linux.sh
./scripts/package-linux.sh deb
```

Nếu muốn đóng gói thêm `.AppImage`:

```bash
curl -fsSL -o /tmp/appimagetool \
  https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage
chmod +x /tmp/appimagetool
sudo mv /tmp/appimagetool /usr/local/bin/appimagetool

APPIMAGE_EXTRACT_AND_RUN=1 ./scripts/package-linux.sh deb appimage
```

---

## 3. Ghi chú tiết kiệm GitHub Actions quota

- Chỉ push nhánh `main` để lưu code (không kích hoạt build release).
- **Không push tag `v*`** khi đang sửa lỗi/test (push tag tự chạy cả Windows 2x + macOS 10x quota).
- Khi cần build trên GitHub Actions, vào tab **Actions → Cross-Platform Release → Run workflow** và chỉ tích đúng nền tảng cần build.
