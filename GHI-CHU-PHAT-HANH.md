BIZZTALK — trợ lý giấy tờ & file cho người Việt. **Miễn phí**, chạy ngay trên máy, dữ liệu không rời khỏi máy bạn.

## Tải bản nào?

| Máy của bạn | Bản Đầy đủ (có AI hỏi tài liệu) | Bản Gọn nhẹ (máy yếu, 8 GB RAM) |
|---|---|---|
| Mac chip Apple (M1, M2, M3, M4…) | `…-Mac-AppleSilicon-DayDu.dmg` | `…-Mac-AppleSilicon-GonNhe.dmg` |
| Mac chip Intel (đời cũ) | `…-Mac-Intel-DayDu.dmg` | `…-Mac-Intel-GonNhe.dmg` |
| Windows 10 / 11 | `…-Windows-DayDu.exe` | `…-Windows-GonNhe.exe` |

Không biết Mac của mình chip gì? Bấm biểu tượng  góc trên trái → **Giới thiệu về Mac này** → xem dòng **Chip**.

## Mở lần đầu

App chưa có chữ ký của Apple/Microsoft nên máy sẽ hỏi lại một lần — đây là bình thường.

- **Mac:** kéo BIZZTALK vào **Applications**, mở một lần → **Cài đặt hệ thống → Quyền riêng tư & Bảo mật → Vẫn mở (Open Anyway)**. Nếu báo "bị hỏng": mở Terminal, dán `xattr -cr "/Applications/BIZZTALK.app"` rồi Enter.
- **Windows:** nếu hiện "Windows đã bảo vệ máy tính của bạn" → bấm **Thông tin bổ sung (More info) → Vẫn chạy (Run anyway)**.

Hướng dẫn đầy đủ có hình: xem `HUONG-DAN-CAI-DAT.md` (Mac) và `HUONG-DAN-CAI-DAT-WINDOWS.md` (Windows) trong mã nguồn.

## Cập nhật

Cài bản mới đè lên bản cũ — tài liệu, cài đặt và lịch sử hỏi đáp được giữ nguyên. Đã có bản hỗ trợ tự cập nhật thì chỉ cần bấm **Cập nhật ngay** khi app báo (hoặc **Cài đặt → Giới thiệu → Kiểm tra bản mới**); app kiểm tra chữ ký trước khi cài. Trên Mac, nhớ kéo BIZZTALK vào thư mục Ứng dụng (Applications) để tự cập nhật được.

## Kiểm tra file tải về (không bắt buộc)

Mỗi bản phát hành có file `SHA256SUMS.txt` chứa mã kiểm tra của từng file cài. Tải từ trang khác ngoài trang Releases này thì **đừng cài**. Muốn chắc chắn file không bị sửa:

- **Mac:** mở Terminal, gõ `shasum -a 256 ` (có dấu cách), kéo file .dmg vào, Enter.
- **Windows:** mở PowerShell, gõ `Get-FileHash ` (có dấu cách), kéo file .exe vào, Enter.

Dãy chữ số hiện ra phải **giống hệt** dòng của file đó trong `SHA256SUMS.txt`.
