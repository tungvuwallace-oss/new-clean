# Kết quả đo tìm kiếm — tu-khoa

Tự sinh bởi `cargo test eval_search` trên 12 tài liệu mẫu trong `eval/tai-lieu/`. “Đúng đoạn” = đoạn trả về thuộc đúng tài liệu và chứa câu trả lời.

| Loại câu hỏi | Số câu | Đúng đoạn ở hạng 1 | Trong top 3 | Trong top 5 | Đúng tài liệu (top 5) |
|---|---|---|---|---|---|
| Hỏi đúng từ trong tài liệu | 14 | 93% | 100% | 100% | 100% |
| Gõ không dấu | 11 | 100% | 100% | 100% | 100% |
| Diễn đạt khác tài liệu | 39 | 92% | 97% | 100% | 100% |
| Hỏi con số, ngày, tiền | 14 | 86% | 86% | 100% | 100% |
| Viết tắt (HĐ, VAT, quý 3…) | 5 | 100% | 100% | 100% | 100% |
| Hỏi tiếng Việt, tài liệu tiếng Anh | 4 | 0% | 25% | 25% | 25% |
| **Tất cả** | **87** | **89%** | **93%** | **97%** | **97%** |

MRR (điểm thứ hạng trung bình, 1 = luôn đúng hạng 1): **0.91**

## Câu chưa tốt (đoạn đúng không nằm trong top 3)

| # | Câu hỏi | Loại | Đoạn đúng | Kết quả đầu tiên |
|---|---|---|---|---|
| 7 | Từ năm thứ hai giá thuê được tăng tối đa bao nhiêu phần trăm? | con-so | hạng 5 | giao-trinh-vi-mo-chuong-2.md · Trang 23 |
| 28 | Nghỉ không phép bao nhiêu ngày thì bị đuổi việc? | dien-dat-khac | hạng 4 | noi-quy-cong-ty.md · Trang 1 |
| 78 | Thanh toán đợt đầu bao nhiêu phần trăm? | con-so | hạng 4 | hoa-don-tien-dien.md · Trang 1 |
| 85 | Máy lọc không khí bảo hành mấy năm? | tieng-anh | ngoài top 10 | bao-gia-may-tinh.md · Trang 1 |
| 86 | Máy lọc dùng cho phòng rộng tối đa bao nhiêu mét vuông? | tieng-anh | ngoài top 10 | bien-ban-hop-quy-3.md · Trang 1 |
| 87 | Máy lọc kêu lạch cạch thì làm sao? | tieng-anh | ngoài top 10 | bao-gia-may-tinh.md · Trang 1 |
