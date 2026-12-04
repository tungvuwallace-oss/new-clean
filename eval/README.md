# Bộ đo chất lượng hỏi đáp tài liệu

Dùng để biết một thay đổi (cách tìm, mô hình vector, mô hình AI, prompt) làm app **tốt lên hay kém đi**,
thay vì đoán.

- `tai-lieu/`: 12 tài liệu mẫu **tự soạn** (hợp đồng thuê nhà, hoá đơn tiền điện, nội quy công ty, biên bản
  họp, giáo trình, đề cương luận văn, hướng dẫn hộ chiếu, công thức nấu ăn, sổ tiêm chủng, báo giá, email du
  lịch, hướng dẫn sử dụng tiếng Anh). Tên người, số liệu, mức phí đều là giả, không phải quy định thật.
  Dòng `=== Trang N ===` đánh dấu trang.
- `cau-hoi.json`: 93 câu hỏi, chia loại:
  `dung-tu` (hỏi đúng từ), `khong-dau` (gõ không dấu), `dien-dat-khac` (hỏi khác chữ trong tài liệu),
  `con-so` (tiền, ngày, phần trăm), `viet-tat`, `tieng-anh` (hỏi tiếng Việt về tài liệu tiếng Anh),
  `khong-co` (tài liệu không có câu trả lời, AI phải nói “không có thông tin”).
  Mỗi câu có `tai_lieu` (file đúng), `chua` (cụm chữ mà đoạn tìm được phải chứa) và `dap_an`
  (mỗi nhóm là các cách viết chấp nhận được; câu trả lời phải khớp mọi nhóm).
- `ket-qua/`: báo cáo tự sinh sau mỗi lần đo.

## Cách chạy

```bash
npm run eval
```
Đo phần tìm kiếm bằng từ khoá (như bản Lite). Chạy cùng bộ test, báo lỗi nếu điểm top 5 tụt dưới 92%.

```bash
cd src-tauri && BZ_EVAL_VECTOR=1 cargo test --lib eval_search_vector -- --ignored --nocapture
```
Bản Full, trên máy có mô hình vector: đo từ khoá + vector.

```bash
cd src-tauri && BZ_EVAL_MODEL=qwen3:4b cargo test --lib eval_answers -- --ignored --nocapture
```
Đo câu trả lời của AI trên máy (cần Ollama đang chạy và đã tải mô hình): đúng ý, biết từ chối khi không có
thông tin, và có bịa con số không có trong tài liệu hay không.

## Thêm câu hỏi

Thêm vào `cau-hoi.json` (giữ `id` tăng dần). Câu nên lấy từ cách người dùng thật hỏi: gõ tắt, không dấu,
hỏi vòng vo. Test `eval_set_is_consistent` kiểm tra mỗi cụm `chua` thật sự có trong tài liệu.

## Lưu ý khi đọc điểm

Tài liệu mẫu ngắn (1–3 trang) nên điểm tìm kiếm cao hơn khi dùng thật với hàng trăm file. Điểm dùng để
**so sánh trước/sau một thay đổi**, không phải để hứa với người dùng.
