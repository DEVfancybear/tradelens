# Kiến trúc

Mọi nguồn dữ liệu ghi vào **một file SQLite** trên máy; app đọc từ đó. Đám mây chỉ giữ bản sao.

```text
Báo cáo HTML/XLSX ─┐
JSON (script Python) ┼─ chọn file ─► core::import ─┐
Notion CSV / API ──┘                                ├─► tradelens-core (SQLite) ◄─► app NSH
                                                    │          ▲
                                                    │          │ changelog
                            Google Drive / OneDrive ◄─► tradelens-cloud ◄─► OpenAI / Gemini (trợ lý AI)
```

Kết nối MT5 trực tiếp (v0.4, `tradelens-mt5`): mỗi tài khoản người dùng đăng nhập có một bản MT5 portable chạy ẩn
và một worker Python (`python/tradelens_worker.py`, gói `MetaTrader5`) nói chuyện với app bằng JSON từng dòng qua
stdin/stdout; luồng `Link` của tài khoản ghi deal thẳng vào SQLite (`source = mt5`) rồi tăng `Revision`. Không có EA;
EA và bridge HTTP của v0.1 đã bỏ.

| Crate | Trách nhiệm | Không làm |
|---|---|---|
| `tradelens-core` | Model, deal → lệnh, thống kê, quy tắc, SQLite, đọc file | Mạng, UI |
| `tradelens-cloud` | OAuth, Drive API, Notion API, OpenAI và Gemini, gộp thay đổi, tải lịch tin Forex Factory | Đọc báo cáo MT5 |
| `tradelens-mt5` | Terminal portable, worker Python, luồng kết nối từng tài khoản, lệnh đóng / sửa SL-TP | Ghi DB, UI |
| `nsh-app-tradelens` | Giao diện, store, điều phối luồng nền | Tính toán nghiệp vụ |

## Trợ lý AI

- `core::assistant`: mọi việc trợ lý làm được với nhật ký, là các công cụ có tên và tham số JSON (tìm lệnh, thống kê, thêm,
  sửa, xoá lệnh và lệnh bỏ lỡ, nhật ký ngày), lời dặn cho model, và phần dữ liệu được phép gửi (`Share`). Không biết gì về mạng.
- `cloud::ai`: nói chuyện với từng dịch vụ (`openai`, `gemini`, đăng nhập `chatgpt`) sau một kiểu chung. Mức suy nghĩ
  (`Effort`) chỉ được gửi khi người dùng chọn; các mức một model nhận lấy từ danh sách model của gói ChatGPT, còn với API key thì
  từ bảng theo tên model trong `effort.rs`, vì hai API đó không liệt kê.
- `app/src/assistant.rs` và `assistant/`: cấu hình, khoá, vòng hỏi → gọi công cụ → trả kết quả (tối đa 16 vòng), sống ở
  owner gốc nên đổi trang không mất. Thêm và sửa chạy ngay kèm "Hoàn tác"; xoá chỉ **đề nghị**, chờ người dùng bấm trên thẻ.
- Trợ lý không có công cụ nào chạm tới lệnh trên MT5.

## Quy ước

- Deal là nguồn sự thật; lệnh và chỉ số luôn tính lại từ deal.
- Lệnh nhập tay hoặc import (Notion…) chưa biết offset server được lưu theo giờ máy của trader, không có múi giờ; khi đó "hôm nay" và "bây giờ" cũng là giờ máy (`zone::stored_now`), không phải UTC.
- Thời gian MT5 là giờ server, lưu nguyên; quy đổi sang giờ địa phương khi hiển thị (`time::Clock`).
- Luồng nền (kết nối MT5, cloud) không chạm signal của UI: chúng tăng `Revision`, UI tải lại.
- Chất lượng code theo [BeautifulRust](https://github.com/morganlinton/BeautifulRust):
  `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, `cargo test` sạch trước mỗi commit.
