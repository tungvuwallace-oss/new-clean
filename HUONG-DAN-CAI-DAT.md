# BIZZTALK — Hướng dẫn cài đặt & sử dụng (macOS)

> **Đổi tên (12/2026):** app nay tên **BIZZTALK** (trước đây: Personal Data Layer). Dữ liệu và cài đặt cũ được giữ nguyên. Bản cũ cài trước đó vẫn nằm trong máy dưới tên cũ — có thể gỡ bản cũ sau khi đã mở BIZZTALK.

Ứng dụng giúp bạn **tìm kiếm và sắp xếp tài liệu ngay trên máy** — riêng tư, chạy hoàn toàn offline, dữ liệu không rời khỏi máy bạn.

---

## Chọn đúng bản cho máy bạn (QUAN TRỌNG)

Cần **macOS 10.15 (Catalina) trở lên**.

Có 2 bản `.dmg` khác nhau tùy loại chip Mac. **Mở nhầm bản sẽ không mở được app** (không phải lỗi, chỉ là sai bản):

- **Mac dùng chip Apple (M1/M2/M3/M4...)** → tải bản **`BIZZTALK-macOS-apple-silicon-full` (hoặc `-lite`)**.
- **Mac dùng chip Intel (đời cũ hơn)** → tải bản **`BIZZTALK-macOS-intel-full` (hoặc `-lite`)**.

**Không biết máy mình chip gì?** Bấm biểu tượng  Apple góc trên trái → **"Giới thiệu về Mac này"** (About This Mac) → xem dòng **Chip** hoặc **Processor**:
- Ghi "Apple M1/M2/M3..." → dùng bản **apple-silicon**.
- Ghi "Intel Core i5/i7/i9..." → dùng bản **intel**.

---

# PHẦN 1 — CÀI ĐẶT

## Bước 1. Mở file cài đặt

1. Bấm đúp vào file `.dmg` **đúng loại chip máy bạn** (xem phần trên) vừa nhận.
2. Một cửa sổ hiện ra → **kéo biểu tượng BIZZTALK vào thư mục Applications** (Ứng dụng).
3. Đóng cửa sổ đó và **Eject** (đẩy ra) ổ đĩa BIZZTALK.

> ⚠️ **Đừng mở app ngay trong cửa sổ `.dmg`.** Mở từ đó macOS sẽ báo *"BIZZTALK is damaged and can't be opened. You should eject the disk image"*. Luôn kéo vào Applications rồi mới mở.

## Bước 2. Mở app lần đầu — ĐỌC KỸ PHẦN NÀY

Đây là bản thử nghiệm **chưa ký chứng chỉ Apple Developer**, nên macOS sẽ chặn lần mở đầu tiên. **Đây là bình thường, không phải app bị lỗi.**

1. Vào **Applications**, bấm đúp **BIZZTALK**. macOS báo *"Apple could not verify…"* → bấm **Done** (Xong).
2. Mở **System Settings** (Cài đặt hệ thống) → **Privacy & Security** (Quyền riêng tư & Bảo mật).
3. Kéo xuống phần **Security** (Bảo mật), thấy dòng *"BIZZTALK was blocked…"* → bấm **Open Anyway** (Vẫn mở), nhập mật khẩu máy nếu được hỏi.
4. Mở lại BIZZTALK → bấm **Open Anyway** lần cuối.

Từ lần sau, mở bình thường bằng bấm đúp.

> Trên macOS 14 trở về trước có thể dùng cách nhanh hơn: **chuột phải** vào BIZZTALK → **Mở** → **Mở**.

## Bước 3. Nếu vẫn báo "bị hỏng" (damaged) hoặc không thấy nút "Open Anyway"

1. Mở ứng dụng **Terminal** (bấm `Cmd + dấu cách`, gõ "Terminal", Enter).
2. **Dán nguyên dòng lệnh sau** vào Terminal rồi bấm **Enter**:

```
xattr -cr "/Applications/BIZZTALK.app"
```

3. Chạy xong (không báo gì là thành công) → **mở lại app** bằng bấm đúp.

> Lệnh này chỉ gỡ "nhãn cách ly" mà macOS gắn cho file tải từ trình duyệt — an toàn, không sửa gì trong app.

## Bước 4. Cấp quyền đọc thư mục

Khi app cần đọc tài liệu (Desktop / Documents / Downloads), macOS sẽ hỏi quyền → bấm **OK / Cho phép** (Allow).

**Nếu tìm kiếm không ra file** (app không đọc được thư mục):
1. Mở **System Settings** (Cài đặt hệ thống).
2. Vào **Privacy & Security** (Quyền riêng tư & Bảo mật) → **Full Disk Access** (Toàn quyền truy cập ổ đĩa).
3. Bật công tắc cho **BIZZTALK**.
4. Mở lại app.

---

# PHẦN 2 — THIẾT LẬP LẦN ĐẦU

Lần đầu mở, app hiện màn hình thiết lập nhanh:

1. **Chào mừng** → bấm **Bắt đầu**.
2. **Hồ sơ + Thư mục:**
   - Điền nghề nghiệp, mục đích dùng app, cách muốn AI trả lời (có thể bỏ trống).
   - Tick các thư mục muốn app tìm kiếm (Desktop / Documents / Downloads). Bỏ tick thư mục không muốn.
   - Bấm **Tiếp tục** — app bắt đầu lập chỉ mục ở nền.
3. **AI & công cụ** (tùy chọn — app vẫn chạy nếu bỏ qua):
   - Bấm **"Dùng cấu hình đề xuất"** để dùng thiết lập tự động cho máy bạn.
   - Hoặc cài AI/OCR (xem Phần 4).
4. Vào app. **Việc lập chỉ mục chạy ngầm** — bạn dùng được ngay, kết quả tìm kiếm sẽ đầy đủ dần.

---

# PHẦN 3 — CÁCH DÙNG

## Tìm kiếm & hỏi đáp (tab đầu tiên)
- Gõ câu hỏi hoặc từ khóa vào ô "Hỏi hoặc tìm trên máy".
- Hỏi kiểu tìm file: *"tìm file về hợp đồng thuê nhà"* → app hiện danh sách file.
- Hỏi kiểu nội dung (cần bật AI): *"hợp đồng này trị giá bao nhiêu?"* → AI trả lời **dựa trên nội dung tài liệu thật**, kèm nguồn.

## Chủ đề — sắp xếp file theo chủ đề
- Bấm **"+ Thêm thư mục"** → chọn thư mục → app phân nhóm file theo chủ đề.
- Xem trước → bấm **"Duyệt & sắp xếp"** để app tạo thư mục con và chuyển file thật vào.
- Có nút **Hoàn tác** nếu muốn trả file về chỗ cũ.

## Dọn dẹp
- Chọn thư mục → app gợi ý: file trùng lặp, file lớn, file tạm/rác, file cũ, nhóm theo loại.
- Chọn file cần xóa → xóa. **File được chuyển vào Thùng rác, khôi phục được** (không xóa vĩnh viễn).

## Mở file bằng BIZZTALK
- **Chuột phải** vào file PDF, Word, Excel, ảnh hoặc file nén → **Mở bằng** → **BIZZTALK** → app hỏi *"Bạn muốn làm gì với file này?"*: hỏi về file, nén, gộp, đóng dấu bản sao, chuyển PDF, giải nén…
- Muốn **luôn** mở loại file đó bằng BIZZTALK: chọn file → `⌘ + I` → mục **Mở bằng** → chọn BIZZTALK → **Thay đổi tất cả**.
- **Luôn sẵn sàng** (Cài đặt → Tìm file nhanh): app mở cùng máy và nằm trên thanh menu, để phím tắt tìm file dùng được ngay. Bấm nút đóng chỉ ẩn cửa sổ; muốn thoát: biểu tượng BIZZTALK trên thanh menu → **Thoát BIZZTALK**.

## Chữ to hơn, sao lưu & đổi máy
- **Cỡ chữ** (Cài đặt → Ngôn ngữ & cỡ chữ): Vừa / Lớn / Rất lớn. Phím tắt: `⌘ +` phóng to, `⌘ −` thu nhỏ, `⌘ 0` về cỡ vừa.
- **Sao lưu** (Cài đặt → Sao lưu & chuyển sang máy mới): bấm **Sao lưu vào Tài liệu** → có file `BIZZTALK sao luu <ngày>.zip`. Đánh dấu **Kèm dữ liệu đã đọc** nếu muốn máy mới khỏi phải đọc lại tài liệu (file lớn hơn).
- **Đổi máy / cài lại máy:** cài BIZZTALK → Cài đặt → **Khôi phục từ file…** → chọn file .zip. Dữ liệu cũ trên máy được tự lưu lại trước, nên chọn nhầm vẫn lấy lại được. API key của chế độ nâng cao không nằm trong file sao lưu — nhập lại nếu dùng.

- **Gặp lỗi?** Cài đặt → Giới thiệu → **Sao chép thông tin để báo lỗi** → dán vào Zalo gửi người hỗ trợ, kèm một câu bạn đang làm gì lúc đó.

## Cài đặt
- **Hồ sơ của bạn:** sửa nghề/mục đích/cách trả lời bất cứ lúc nào.
- **Thư mục theo dõi:** thêm/bỏ thư mục, xem trạng thái lập chỉ mục, tạm dừng.
- **Thiết lập lại trợ lý:** chạy lại màn hình thiết lập ban đầu (không xóa dữ liệu đã có).

---

# PHẦN 4 — (TÙY CHỌN) BẬT AI & OCR

App **tìm kiếm & sắp xếp được mà không cần** phần này. Bật thêm nếu muốn mạnh hơn:

## AI trả lời — cài Ollama
1. Tải **Ollama**: https://ollama.com/download
2. Cài như app bình thường → **mở Ollama lên một lần**.
3. Trong màn hình thiết lập của app (hoặc Cài đặt), bấm **Tải mô hình** → tải `qwen2.5:3b` (khoảng 2GB, tải một lần, sau đó chạy offline).

## OCR — đọc chữ trong ảnh
Muốn tìm kiếm chữ bên trong ảnh / hóa đơn / ảnh chụp màn hình:
1. Cài **Homebrew** (nếu chưa có): xem https://brew.sh
2. Mở **Terminal**, dán:
```
brew install tesseract tesseract-lang
```

---

# CÂU HỎI THƯỜNG GẶP

**Dữ liệu của tôi có bị gửi lên mạng không?**
Không. Mọi tài liệu, chỉ mục, tìm kiếm đều nằm trên máy bạn. (Chỉ việc tải Ollama/model cần mạng một lần.)

**App có cần internet không?**
Không, để dùng các chức năng chính.

**Máy 8GB RAM chạy được không?**
Được. App lập chỉ mục từ từ ở nền để không làm chậm máy.

**Xóa file trong Dọn dẹp có mất luôn không?**
Không — file vào Thùng rác, khôi phục được.

**Lập chỉ mục mất bao lâu?**
Tùy số lượng file. App chạy ngầm; bạn dùng được ngay, kết quả đầy đủ dần. Xem trạng thái ở Cài đặt → Thư mục theo dõi.

**Tôi tắt app thì có còn lập chỉ mục không?**
Không — app chỉ lập chỉ mục khi đang mở. Mở lại app là nó tiếp tục.
