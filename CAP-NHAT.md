# Tự cập nhật trong app

Người dùng thấy băng **"Đã có BIZZTALK 1.2.0 — Cập nhật ngay"** ở Trang chủ (hoặc trong *Cài đặt → Giới thiệu*). Bấm một nút: app tải bản mới, **kiểm tra chữ ký**, cài đè lên, rồi khởi động lại. Tài liệu, cài đặt và lịch sử được giữ nguyên. Gói Gọn nhẹ chỉ cập nhật lên Gọn nhẹ, Đầy đủ lên Đầy đủ.

Không cần tài khoản Apple Developer hay chứng chỉ ký Windows. Chữ ký ở đây là **khoá riêng của dự án** (minisign, chuẩn của Tauri):
- Khoá công khai nằm sẵn trong app.
- File tải về mà không đúng chữ ký thì app **không cài**, nên dù ai đó tráo được file trên đường truyền cũng không cài được bản giả.

## 1. Tạo khoá (làm một lần)

```bash
npx tauri signer generate -w ~/.tauri/bizztalk.key
```

Đặt một mật khẩu khi được hỏi. Lệnh tạo hai file:
- `~/.tauri/bizztalk.key`: khoá **bí mật**. Không bao giờ commit, không gửi qua Zalo/email.
- `~/.tauri/bizztalk.key.pub`: khoá **công khai**.

## 2. Đưa khoá lên GitHub

Trong repo, vào **Settings → Secrets and variables → Actions**.

**Secrets** (tab *Secrets*, ẩn hoàn toàn):

| Tên | Giá trị |
|---|---|
| `TAURI_SIGNING_PRIVATE_KEY` | toàn bộ nội dung file `bizztalk.key` |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | mật khẩu đã đặt |

**Variables** (tab *Variables*):

| Tên | Giá trị |
|---|---|
| `BIZZTALK_UPDATER_PUBKEY` | toàn bộ nội dung file `bizztalk.key.pub` |

Thiếu một trong các giá trị trên thì bản build vẫn chạy bình thường, nhưng **không tự cập nhật được**: nút "Tải bản mới" sẽ mở trang tải về như trước.

## 3. Phát hành

1. Đẩy tag:
   ```bash
   git tag v1.1.0
   ```
   ```bash
   git push origin v1.1.0
   ```
2. Workflow *Phát hành bản mới* chạy:
   - ghi `1.1.0` vào `package.json`, `tauri.conf.json`, `Cargo.toml`;
   - build và ký gói cập nhật (`.app.tar.gz` cho Mac, file `.exe` cho Windows);
   - tạo `latest-full.json` và `latest-lite.json`.
3. Bản phát hành ở dạng **nháp**. Kiểm tra xong bấm **Publish** thì app của người dùng mới thấy bản mới, vì app chỉ đọc `releases/latest`.

App tự hỏi GitHub "bản mới nhất là số mấy" **tối đa mỗi ngày một lần**, 20 giây sau khi mở. Người dùng tắt được trong Cài đặt. Lần hỏi đó không gửi gì về người dùng.

## 4. Lưu ý quan trọng

- **Bản đầu tiên có khoá phải cài bằng tay.** Bản đang dùng chưa có khoá công khai thì không tự cập nhật lên được; từ bản có khoá trở đi thì tự động.
- **Mất khoá bí mật** thì các máy đang dùng không tự cập nhật được nữa: phải tạo khoá mới và người dùng tải tay một lần. Hãy sao lưu `bizztalk.key` (USB, két sắt BIZZTALK…).
- **Lộ khoá bí mật** thì người khác ký được bản giả. Đổi khoá ngay (tạo khoá mới, thay Secrets/Variables, phát hành bản mới) và báo người dùng tải tay.
- **Mac:** app phải nằm trong thư mục *Ứng dụng (Applications)*. Chạy thẳng từ file .dmg hay từ Tải về thì macOS không cho app tự thay mình; app sẽ nhắc kéo vào Applications.
- **Windows:** trình cài đặt chạy ở chế độ có thanh tiến độ, không hỏi gì thêm, rồi tự mở lại app.
- Không hạ cấp: app chỉ cài bản có số **lớn hơn** bản đang dùng.

## 5. Kiểm tra

```bash
npm run test:update
```
```bash
npm run test:phathanh
```
```bash
cd src-tauri && cargo test --no-default-features --lib update
```
