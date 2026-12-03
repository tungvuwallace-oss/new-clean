# BIZZTALK — Hướng dẫn cài đặt & sử dụng (Windows)

> **Đổi tên (12/2026):** app nay tên **BIZZTALK** (trước đây: Personal Data Layer). Dữ liệu và cài đặt cũ được giữ nguyên. Bản cũ cài trước đó vẫn nằm trong máy dưới tên cũ — có thể gỡ bản cũ sau khi đã mở BIZZTALK.

Ứng dụng giúp bạn **tìm kiếm và sắp xếp tài liệu ngay trên máy** — riêng tư, chạy hoàn toàn offline, dữ liệu không rời khỏi máy bạn.

---

# PHẦN 1 — CÀI ĐẶT

## Bước 1. Chạy file cài đặt

1. Bấm đúp vào file **`BIZZTALK_x.x.x_x64-setup.exe`** vừa nhận.
2. Nếu Windows hiện cảnh báo **"Windows protected your PC"** (SmartScreen) — vì đây là bản thử nghiệm chưa mua chứng chỉ ký:
   - Bấm **More info** (Thêm thông tin).
   - Bấm **Run anyway** (Vẫn chạy).
3. Làm theo trình cài đặt → **Next / Install / Finish**.
4. App xuất hiện trong Start Menu (và Desktop nếu chọn).

> Cảnh báo SmartScreen là bình thường với app chưa ký. App không chứa mã độc.

## Bước 2. Mở app

Mở **BIZZTALK** từ Start Menu. Lần đầu mở sẽ có màn hình thiết lập nhanh.

---

# PHẦN 2 — THIẾT LẬP LẦN ĐẦU

1. **Chào mừng** → **Bắt đầu**.
2. **Hồ sơ + Thư mục:**
   - Điền nghề nghiệp, mục đích, cách muốn AI trả lời (có thể bỏ trống).
   - Tick thư mục muốn app tìm kiếm (Documents / Desktop / Downloads).
   - **Tiếp tục** — app bắt đầu lập chỉ mục ở nền.
3. **Thiết lập AI** (tùy chọn — app vẫn chạy nếu bỏ qua):
   - Bấm **"Dùng cấu hình đề xuất"**.
   - Nếu máy chưa có AI, app sẽ hỏi xác nhận rồi **tự tải và thiết lập** (cần internet một lần). Bạn không cần cài gì thủ công.
4. Vào app. Việc lập chỉ mục chạy ngầm — dùng được ngay.

## (Tuỳ chọn) Cài "đọc chữ trên ảnh" — OCR

Cần cho bản **Full** khi muốn app đọc chữ trên ảnh chụp / PDF scan: tìm nội dung trong ảnh, **tự đặt tên hồ sơ** theo
giấy tờ, **tìm giấy tờ nhạy cảm theo nội dung** (Két sắt), **đọc hoá đơn PDF/ảnh**. Không cài thì các phần khác vẫn chạy.

1. Tải **Tesseract OCR for Windows** (bản của UB Mannheim) tại: `https://github.com/UB-Mannheim/tesseract/wiki` → file
   `tesseract-ocr-w64-setup-….exe`.
2. Chạy file cài. Ở bước chọn thành phần, mở **Additional language data (download)** → tick **Vietnamese**
   (tiếng Anh có sẵn). Giữ nguyên thư mục cài mặc định (`C:\Program Files\Tesseract-OCR`) — BIZZTALK tự tìm ở đó,
   **không cần** thêm vào PATH.
3. Mở lại BIZZTALK → **Cài đặt** → mục OCR phải báo **sẵn sàng**.

PDF scan (không có chữ chọn được) còn cần **Poppler**: tải bản Windows tại
`https://github.com/oschwartz10612/poppler-windows/releases`, giải nén, rồi thêm thư mục `Library\bin` bên trong vào
PATH (Start → "Edit the system environment variables" → Environment Variables → Path → New). Ảnh chụp và PDF có chữ
thì không cần Poppler.

---

# PHẦN 3 — CÁCH DÙNG

## Tìm kiếm & hỏi đáp (tab đầu)
- Gõ câu hỏi hoặc từ khóa.
- Tìm file: *"tìm file về hợp đồng"* → hiện danh sách file.
- Hỏi nội dung (cần AI): *"hợp đồng này trị giá bao nhiêu?"* → AI trả lời **dựa trên tài liệu thật**, kèm nguồn.

## Chủ đề — sắp xếp file
- **"+ Thêm thư mục"** → chọn thư mục → app phân nhóm theo chủ đề → **Duyệt & sắp xếp** (có Hoàn tác).

## Dọn dẹp
- Chọn thư mục → gợi ý file trùng / lớn / tạm-rác / cũ / theo loại.
- Xóa → file vào **Thùng rác (Recycle Bin)**, khôi phục được.

## Cài đặt
- **Hồ sơ**, **Thư mục theo dõi** (thêm/bỏ, xem tiến trình từng thư mục), **Thiết lập lại trợ lý**.

---

# CÂU HỎI THƯỜNG GẶP

**Dữ liệu có bị gửi đi đâu không?** Không. Mọi thứ nằm trên máy bạn. (Chỉ việc tải AI/model cần mạng một lần.)

**Cần internet không?** Không, cho các chức năng chính.

**App có tự cài AI không?** Có — khi bạn đồng ý ở bước thiết lập, app tự tải và chạy nền, bạn không cần mở Command Prompt hay cài gì thủ công.

**Xóa trong Dọn dẹp có mất luôn không?** Không — vào Recycle Bin, khôi phục được.

**Máy yếu chạy được không?** Được. App lập chỉ mục từ từ ở nền.

---

# KHẮC PHỤC SỰ CỐ

- **App không mở / thiếu WebView2:** cài **Microsoft Edge WebView2 Runtime** (miễn phí, tải từ trang Microsoft). Win10/11 mới thường có sẵn.
- **AI không trả lời:** vào Cài đặt kiểm tra trạng thái AI; thử "Thiết lập lại trợ lý". Cần internet lần đầu để tải.
- **Tìm kiếm không ra file:** đảm bảo thư mục đã được thêm trong Cài đặt → Thư mục theo dõi, và chờ tiến trình lập chỉ mục chạy.
