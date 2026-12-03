# BIZZTALK — Lộ trình tính năng (Lite / Full)

_Lập 2026-12-03. Nguyên tắc chia bản: **Lite = mọi thứ không cần AI** (nhẹ, chạy mọi máy).
**Full = Lite + phần cần AI / mô hình nặng** (OCR, giọng nói, hiểu câu tự do)._

Định vị: **"Trợ lý giấy tờ & file cho người Việt — an toàn vì không rời khỏi máy."**

| Đợt | Tính năng | Lite | Full thêm | Trạng thái |
|---|---|---|---|---|
| 1 | **Đóng dấu bản sao giấy tờ** (chữ chéo mờ lặp lại trên ảnh/PDF, vd "Chỉ dùng để nộp hồ sơ tại …") | ✓ | | xong |
| 1 | **Hồ sơ nộp online**: ảnh chụp giấy tờ → tự cắt mép, làm nét/tăng tương phản → gộp PDF (kèm PDF có sẵn) → tuỳ chọn đóng dấu → **nén về dưới X MB** | ✓ | Tự đặt tên file theo nội dung (OCR) | xong (Full: tự đặt tên — xong) |
| 1 | **Nén PDF/ảnh về dung lượng mục tiêu** ("dưới 2 MB") — nén lại ảnh bên trong PDF bằng Rust thuần, Ghostscript nếu có | ✓ | | xong |
| 1 | **Đọc ảnh HEIC (iPhone)** — macOS dùng `sips` có sẵn; Windows qua codec HEIF của hệ thống (Windows chưa kiểm trên máy thật) | ✓ | | xong |
| 2 | **Dọn Zalo**: file/ảnh/video đã nhận qua Zalo PC, lọc theo độ cũ, bản trùng — không đụng dữ liệu tin nhắn | ✓ | | xong (cần xác nhận thư mục trên máy có Zalo PC) |
| 2 | **Lọc ảnh chụp màn hình, ảnh mờ, ảnh tối** để dọn | ✓ | | xong |
| 3 | **Chuyển file điện thoại ↔ máy qua Wi-Fi bằng QR** (máy chạy server tạm trong mạng nội bộ, có mã PIN, tự tắt) | ✓ | | xong |
| 3 | **Két sắt riêng tư**: thư mục mã hoá bằng mật khẩu; tìm file nhạy cảm theo tên/vị trí | ✓ | Nhận diện file nhạy cảm theo **nội dung** (OCR: CCCD, sao kê…) | xong (Lite: theo tên; Full: theo nội dung — xong) |
| 4 | **Hoá đơn điện tử**: đọc XML hoá đơn (chuẩn TCT), đặt tên, xếp theo tháng/nhà cung cấp, xuất Excel tổng hợp | ✓ (XML) | Đọc hoá đơn **PDF/ảnh** (OCR + AI) | xong (Full: OCR cần thử với hoá đơn chụp thật) |
| 5 | **Nói là làm**: ô lệnh hiểu nhiều câu hơn | ✓ (quy tắc) | **Giọng nói tiếng Việt offline** (Whisper) + hiểu câu tự do bằng AI local | xong (giọng nói cần thử trên máy thật) |
| 6 | **Tìm file nhanh toàn máy** bằng phím tắt (kiểu Everything/Spotlight) | ✓ | Tìm theo nội dung (đã có ở Hỏi tài liệu) | Lite xong (phím tắt toàn máy cần thử trên máy thật) |
| 6 | **Tự cập nhật phiên bản** | ✓ | | cần quyết định nơi đặt bản cập nhật (repo đang private) |
| 6 | **Ký số app** (Apple Developer ID + notarize; chứng chỉ code signing Windows) | ✓ | | **cần tài khoản/chứng chỉ của chủ dự án** |

## Cần chủ dự án cung cấp
- Tài khoản **Apple Developer Program** (99 USD/năm) để mở app trên Mac không cảnh báo.
- **Chứng chỉ code signing Windows** (hết cảnh báo SmartScreen).
- Nơi phát hành bản cập nhật (repo public riêng cho bản phát hành, hoặc máy chủ/tên miền).
- Một máy Windows có **Zalo PC** để xác nhận đường dẫn thư mục Zalo trước khi bật "Dọn Zalo".

## Bản Full — đọc giấy tờ theo nội dung (`papers.rs`)
Một lõi dùng chung cho 3 tính năng Full: chữ lấy qua cổng C3 (Tesseract, ngay trên máy) → **luật** nhận loại giấy
(18 loại: CCCD, CMND, hộ chiếu, khai sinh, kết hôn, cư trú, bằng lái, đăng ký xe, sổ đỏ, BHYT, hoá đơn, sao kê,
phiếu lương, hợp đồng, bằng tốt nghiệp, bảng điểm, sơ yếu lý lịch, giấy khám sức khoẻ), tên chủ giấy tờ, các trường
hoá đơn → **AI local (Ollama)** chỉ được hỏi khi luật không tìm ra, và mọi giá trị AI trả về phải **có thật trong chữ
đã đọc** mới được dùng (AI chỉ chọn và chép, không bịa được).
- **Hồ sơ nộp online**: để trống tên → file tên theo giấy tờ bên trong, vd `CCCD, Giay khai sinh - Nguyen Van An.pdf`
  (không dấu cho cổng dịch vụ công).
- **Két sắt**: "Đọc cả nội dung ảnh/PDF" — đọc 150 ảnh/PDF mới nhất (tối đa 3 phút) ở Màn hình nền/Tài liệu/Tải về,
  nhận ra CCCD, sao kê… dù tên là `IMG_2031.jpg`. Kết quả theo nội dung **không tick sẵn** — người dùng xác nhận.
- **Hoá đơn**: PDF/ảnh không có XML cũng được đọc, xếp cùng chỗ; cột Excel "Đọc từ" ghi "OCR — nên kiểm tra". PDF
  in ra từ XML (cùng tên) không đọc lại; hoá đơn có cả XML lẫn bản chụp chỉ lấy bản XML.
- **Windows**: app tự tìm Tesseract ở thư mục cài mặc định (`Program Files\Tesseract-OCR`, `%LOCALAPPDATA%\Programs\…`,
  shim của winget) dù không có trong PATH, và chạy không hiện cửa sổ console. Hướng dẫn cài Windows có bước cài
  Tesseract (tick Vietnamese) + Poppler cho PDF scan. Thông báo lỗi/gợi ý cài theo đúng hệ điều hành.
- **Còn phải thử trên máy thật**: ảnh chụp giấy tờ thật (nghiêng, mờ, ánh đèn); cài Tesseract trên một máy Windows
  thật theo hướng dẫn.

