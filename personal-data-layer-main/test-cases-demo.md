# Test case demo — Personal Data Layer (Asoka)

> Chạy lần lượt từ trên xuống. Mỗi case ghi rõ: Mục tiêu → Các bước → Kỳ vọng.
> Tick vào ô khi case chạy đúng; ghi chú lại nếu sai để báo lại.

**Chuẩn bị:** `ollama serve` đang chạy, đã có `qwen2.5:3b` (hoặc model bạn chọn).

---

## 1. Phiên & cây duyệt máy

- [ ] Mở app → trang chủ hiện lưới phiên. Tạo phiên mới, đặt tên.
- [ ] Vào phiên → cột trái có "TRONG PHIÊN" (trống) + "DUYỆT MÁY" (cây Nhà/Desktop/Documents/Downloads).
- [ ] Bấm mở một thư mục trong cây → tải danh sách con (không đơ máy).
- [ ] Tick một **thư mục nhỏ** (vài file) → tự chuyển vào "TRONG PHIÊN", tự index.
- [ ] Tick một **thư mục >15 tài liệu** → hiện hộp thoại xác nhận số lượng trước khi index.

**Kỳ vọng:** cây duyệt mượt, tick/bỏ tick phản ánh đúng vào "Trong phiên".

---

## 2. Index 2 pha (tìm ngay, AI ngấm sau)

- [ ] Ngay sau khi tick nguồn mới, để ý dòng trạng thái dưới sidebar: "Đang đọc văn bản…" rồi chuyển "Sẵn sàng tìm · đang ngấm AI X/Y…".
- [ ] **Trong lúc** dòng "ngấm AI X/Y" còn đang chạy, hỏi ngay một câu có từ khoá chắc chắn xuất hiện trong file → vẫn ra kết quả (tìm từ khoá hoạt động dù embedding chưa xong).
- [ ] Đợi tới khi hiện "…· sẵn sàng" → hỏi lại câu hỏi ngữ nghĩa (không trùng từ) → kết quả tốt hơn.

**Kỳ vọng:** không phải chờ index xong mới dùng được; chất lượng tăng dần theo thời gian.

---

## 3. Huỷ index giữa chừng

- [ ] Tick một thư mục lớn, xác nhận index.
- [ ] Trong lúc đang chạy, bấm **Huỷ**.
- [ ] Index dừng gần như ngay; phần đã xong vẫn được giữ (thử tick lại — không index lại từ đầu).

---

## 4. Sập app do PDF lỗi (vá crash)

- [ ] Nếu có file PDF từng gây crash trước đây (log kiểu `DeviceN`), tick nó vào phiên.
- [ ] **Kỳ vọng:** app **không sập**; file đó bị bỏ qua (đếm vào "failed"), các file khác vẫn index bình thường.

---

## 5. Chat — trả lời đúng có trong nguồn

- [ ] Hỏi một câu có đáp án rõ ràng trong file đã index (vd giá thuê nhà, một con số cụ thể).
- [ ] **Kỳ vọng:** thẻ "TRẢ LỜI BẰNG AI · đối chiếu nguồn" + câu trả lời có `[tên file · vị trí]`; mục "NGUỒN" bên dưới khớp đúng.

---

## 6. Chat — trung thực khi KHÔNG có trong nguồn

- [ ] Hỏi một câu chắc chắn **không** có trong tài liệu (vd hỏi về chủ đề hoàn toàn khác).
- [ ] **Kỳ vọng:** *"AI không tìm thấy câu trả lời cho câu hỏi này trong nguồn của phiên."* + mục thu gọn "▸ Xem 3 đoạn gần nhất (có thể không liên quan)" — **không** bịa thông tin ngoài nguồn.

---

## 7. Query-rewriting (tìm chéo ngôn ngữ)

- [ ] Nếu có tài liệu tiếng Anh trong phiên, hỏi bằng tiếng Việt dùng từ dễ nhầm nghĩa (vd "mô hình kinh doanh" khi file là "business model").
- [ ] **Kỳ vọng:** kéo đúng được đoạn tiếng Anh liên quan lên nguồn, trả lời bám đúng nội dung (so với trước đây có thể bịa hoặc trật nguồn).

---

## 8. Bấm nguồn → xem trước đúng chỗ

- [ ] Trong một câu trả lời, bấm vào một thẻ nguồn ở khung chat.
- [ ] **Kỳ vọng:** cột phải hiện hộp **"Đoạn được trích dẫn · Trang N"** đúng nội dung; nếu là PDF, khung xem trước **nhảy đúng tới trang đó** (kể cả file rất dài, vd trang 500+).

---

## 9. Tóm tắt file (cột phải)

- [ ] Chọn một file tài liệu bất kỳ ở cột trái để xem trước.
- [ ] Bấm **"Tóm tắt bằng AI"** ở mục Tóm tắt.
- [ ] **Kỳ vọng:** vài giây sau ra đoạn tóm tắt tiếng Việt 3-5 câu; bấm "Tóm tắt lại" ra bản khác/tương tự.

---

## 10. Cài đặt — Ollama

- [ ] Vào **Cài đặt** → thấy "Ollama đang chạy · N model"; đổi model trong dropdown.
- [ ] Tắt công tắc "Bật trả lời AI" → quay lại chat, hỏi lại → chỉ còn đoạn trích, không có thẻ AI (và không gọi rewrite/tóm tắt nữa).
- [ ] Bật lại → hoạt động như cũ.

---

## 11. Dọn dẹp

- [ ] Vào mục **Dọn dẹp** → "Chọn thư mục" (thử với Downloads hoặc thư mục có nhiều file).
- [ ] Tab **"File lớn"**: liệt kê đúng, sắp xếp giảm dần theo dung lượng.
- [ ] Tab **"Trùng lặp"**: tìm ra các nhóm file trùng (chờ vài giây nếu thư mục lớn); mỗi nhóm tự tick sẵn "giữ lại 1, chọn phần còn lại".
- [ ] Tick vài file → bấm **"Chuyển vào Thùng rác"** → có hộp xác nhận → xác nhận → file biến mất khỏi danh sách.
- [ ] Mở Thùng rác của macOS → xác nhận file thật sự nằm trong đó (khôi phục được, không mất vĩnh viễn).

---

## 12. Đa phiên độc lập

- [ ] Tạo phiên thứ 2, thêm nguồn khác với phiên 1.
- [ ] Hỏi chat ở phiên 2 → không thấy thông tin của phiên 1 lẫn vào.
- [ ] Quay lại phiên 1 → dữ liệu/chỉ mục vẫn nguyên, không bị xoá.
- [ ] Đóng app, mở lại → cả 2 phiên còn nguyên (khôi phục đúng phiên đang mở).

---

## Ghi chú khi báo lỗi

Nếu case nào sai, gửi kèm:
1. Số case + bước gây lỗi.
2. Ảnh chụp màn hình (nếu là UI).
3. Dòng lỗi trong Terminal nơi chạy `npm run tauri dev` (nếu có).
