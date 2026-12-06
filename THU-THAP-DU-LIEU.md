# Thu thập dữ liệu sử dụng (tự nguyện, ẩn danh)

Mục tiêu: biết người Việt **thật sự dùng BIZZTALK thế nào**, để biết nên làm, sửa hay bỏ tính năng nào. Nhưng không bao giờ đổi lòng tin của người dùng lấy dữ liệu.

## 1. Nguyên tắc (không thương lượng)

1. **Tắt cho đến khi người dùng đồng ý.** App hỏi **một lần**, từ lần mở thứ 3, bằng một thẻ nhỏ ở góc màn hình. Thẻ không chặn công việc. Trả lời "Không, cảm ơn" thì app không bao giờ hỏi lại.
2. **App chạy y hệt** dù người dùng chọn gì. Không có tính năng nào bị khoá vì không đồng ý.
3. **Không bao giờ thu nội dung:** tên file, đường dẫn, chữ trong tài liệu, câu hỏi, câu trả lời, ghi chú, email, số điện thoại, CCCD, số tài khoản.
   - Lớp 1 (giao diện): mọi giá trị phải là số, có/không, hoặc mã ngắn kiểu `pdfsmall`. Còn lại bị bỏ trước khi vào hàng đợi.
   - Lớp 2 (lõi Rust): kiểm tra lại cả gói. Gói nào có dáng đường dẫn, email hay dãy số dài thì **không gửi**.
4. **Số lượng theo nhóm**, không ghi số chính xác: "2-5 file", "1-10MB", "2-10 giây". Thời điểm làm tròn đến phút.
5. **Mã ẩn danh** là số ngẫu nhiên, không gắn với tên hay tài khoản. Người dùng tạo lại mã mới được bất kỳ lúc nào.
6. **Người dùng làm chủ dữ liệu** (đúng tinh thần Nghị định 13/2023/NĐ-CP), trong *Cài đặt → Giúp cải thiện BIZZTALK*:
   - chọn mức Tắt / Cơ bản / Chi tiết;
   - xem nguyên văn dữ liệu sắp gửi;
   - xoá dữ liệu đang chờ gửi;
   - tạo mã mới.
7. **Địa chỉ nhận được khoá cứng lúc build.** Giao diện không đổi được nơi gửi. Bản build không có địa chỉ thì không gửi đi đâu cả (người dùng vẫn tự sao chép gửi qua Zalo được).
8. **Không giữ quá 13 tháng.** Script máy nhận có hàm `xoaDuLieuCu`.

## 2. Thu thập gì

| Sự kiện | Mức | Nội dung (ví dụ) | Trả lời câu hỏi |
|---|---|---|---|
| `app_open` | Cơ bản | bản, chế độ, ngôn ngữ, cỡ chữ, số lần mở (nhóm), RAM (≤8 / 9-16 / >16 GB) | Ai đang dùng, máy mạnh hay yếu, có quay lại không |
| `screen` | Cơ bản | `tools`, `cleaner`, `notebooks`… | Màn hình nào được dùng nhiều |
| `tool_open` | Cơ bản | `tool=pdfsmall`, `mode`, số file (nhóm) | Công cụ nào hot |
| `tool_done` / `clean_done` / `sort_done` | Cơ bản | số file, dung lượng dọn (nhóm), thành công không | Công cụ có làm xong việc không |
| `search` | Cơ bản | số kết quả (nhóm), có mở file không | Tìm file có hiệu quả không |
| `ask` | Cơ bản | AI trên máy / AI nâng cao / chỉ tìm, thành công không, số nguồn | AI trả lời được không |
| `feature` | Cơ bản | `backup`, `vault_add`, `transfer_start`, `open_with`, `security_check`, `paper_add` (loại giấy tờ, có ngày hay không — không bao giờ có ngày cụ thể), `update_install` (cập nhật thành công không), `paper_calendar` (qua mã QR hay file, số giấy tờ theo nhóm)… | Tính năng phụ có ai dùng |
| `error` | Cơ bản | màn hình xảy ra lỗi | Chỗ nào hay lỗi |
| `timing` | Chi tiết | `what=ask`, `ms=2-10s` | Chỗ nào chậm |
| `funnel` | Chi tiết | `onboarding` bước 1→4, `ollama` / `ai_install` từng giai đoạn | **Người dùng bỏ cuộc ở bước nào** |
| `file_mix` | Chi tiết | `ext=pdf`, số file, cỡ (nhóm) | Người Việt hay làm việc với loại file gì |
| `setting` | Chi tiết | `text_size=large`, `mode=lite`… | Cài đặt nào được đổi (VD: bao nhiêu người cần chữ to) |
| `ai_feedback` | Chi tiết | 👍/👎, AI trên máy hay nâng cao, câu trả lời hay bản nháp | Chất lượng AI thực tế |
| `error_detail` | Chi tiết | lời nhắn lỗi đã xoá tên file, đường dẫn, con số | Sửa lỗi cụ thể |
| `survey` | Chi tiết | dùng để làm gì (học tập, văn phòng, kế toán…), biết app qua đâu (Zalo, Facebook, TikTok…) | Nhóm người dùng, kênh lan truyền |
| Góp ý | Riêng | chữ người dùng tự viết và tự bấm Gửi | Nhu cầu chưa có trong app |

Muốn thêm sự kiện mới: thêm vào `EVENTS` trong `src/lib/telemetry-core.ts` (sự kiện không có trong danh sách sẽ không bao giờ được ghi), cập nhật bảng này, rồi gọi `track("ten_su_kien", {...})`.

## 3. Dựng máy nhận miễn phí (Google Sheets, khoảng 10 phút)

1. Tạo một Google Sheet mới, đặt tên ví dụ "BIZZTALK thống kê".
2. **Tiện ích mở rộng → Apps Script**. Xoá code mẫu, dán toàn bộ file `tools/thu-thap/apps-script.gs`, bấm Lưu.
3. **Triển khai → Tùy chọn triển khai mới → Ứng dụng web**:
   - *Thực thi dưới dạng:* **Tôi**
   - *Người có quyền truy cập:* **Bất kỳ ai**

   Bấm Triển khai, cấp quyền, rồi sao chép **URL ứng dụng web** (dạng `https://script.google.com/macros/s/…/exec`).
4. Trên GitHub: **Settings → Secrets and variables → Actions → Variables → New repository variable**:
   - Tên `BIZZTALK_TELEMETRY_URL`
   - Giá trị là URL vừa chép.

   Từ bản phát hành sau, app có địa chỉ nhận.
5. Build trên máy mình (nếu cần):
   ```bash
   BIZZTALK_TELEMETRY_URL="https://script.google.com/macros/s/…/exec" npm run tauri build
   ```
6. (Nên làm) Trong Apps Script: **Trình kích hoạt → Thêm** → hàm `xoaDuLieuCu`, chạy hằng ngày.

Google Sheets chứa được khoảng 10 triệu ô, tức khoảng 1 triệu sự kiện. Khi gần đầy thì chuyển sang PostHog (máy chủ EU) hoặc Supabase. Lúc đó chỉ cần đổi URL, app không phải sửa.

## 4. Đọc dữ liệu để tối ưu (gợi ý bảng tổng hợp / Pivot)

| Câu hỏi | Cách xem trong Sheet |
|---|---|
| Công cụ nào được dùng nhiều nhất? | Lọc `su_kien = tool_open`, pivot theo `chi_tiet` (tool) → đếm |
| Người dùng bỏ cuộc khi cài AI ở đâu? | `funnel` với `flow=ai_install` → đếm số mã ẩn danh ở mỗi `step` |
| Có quay lại không? | `app_open` → số mã ẩn danh khác nhau theo tuần |
| Máy người dùng yếu hay mạnh? | `app_open` → pivot `ram` → chọn mô hình AI mặc định cho hợp |
| AI trả lời có tốt không? | `ai_feedback` → tỉ lệ `good=true`, so AI trên máy và AI nâng cao |
| Chỗ nào hay lỗi? | `error` theo `where`; `error_detail` để xem lời nhắn |
| Nên làm gì tiếp? | Trang `feedback` + `survey` (nhóm người dùng nào đông nhất) |

Quyết định dựa trên **số mã ẩn danh khác nhau** (bao nhiêu người), không dựa trên số sự kiện: một người bấm 100 lần không có nghĩa là 100 người cần.

## 5. Kiểm tra

- Logic: `npm run test:telemetry` (lọc giá trị, xoá thông tin cá nhân khỏi lời nhắn lỗi, mức đồng ý, nhóm số liệu, giới hạn hàng đợi).
- Lõi: `cargo test --no-default-features --lib telemetry` (gói có đường dẫn, email, CCCD, số điện thoại bị từ chối; chấp nhận chuyển hướng của Apps Script).
