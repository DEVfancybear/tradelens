# Lộ trình

Ngày là ước lượng cho một người làm toàn thời gian; mỗi mốc kết thúc khi đạt tiêu chí hoàn thành.

| Mốc | Phạm vi | Dự kiến | Tiêu chí hoàn thành |
|---|---|---|---|
| **v0.0 Khung** ✅ | Workspace, domain, gom deal → lệnh, thống kê, khung bridge/cloud/import/Notion, app NSH với shell và trang placeholder, EA, Python, CI | 21/11/2026 | `clippy -D warnings` và test sạch |
| **v0.1 Dữ liệu MT5** | Truy vấn DB, bridge chạy thật, EA và Python đầy đủ, import HTML/XLSX, trang Lệnh và chi tiết lệnh (nhật ký), Tổng quan với chỉ số và equity curve | 12/12/2026 | Lệnh đóng hiện trong app ≤ 5 giây; số liệu khớp báo cáo MT5 |
| **v0.2 Phân tích & kỷ luật** | Lịch P/L, Phân tích theo symbol/giờ/phiên/setup, quy tắc và vi phạm, checklist, nhật ký ngày, import Notion CSV; nhật ký nâng cao: form tuỳ biến kiểu Notion, kế hoạch lúc vào vs thực tế (popup khi EA báo lệnh mới), hạng setup & điểm thực thi, lý do thoát, playbook, chi phí của lỗi, nhiều ảnh chart (EA tự chụp), lệnh bỏ lỡ, tổng kết tuần/tháng + hàng chờ, tìm kiếm toàn văn + mẫu ghi chú | 26/12/2026 | Mọi trang placeholder đã thay bằng màn hình thật |
| **v0.3 Đám mây** ✅ | Đăng nhập Google/Microsoft, sync Google Drive/OneDrive (tự động mỗi 15 phút và khi đóng app), khôi phục sang máy mới, Notion API và file zip Notion kèm ảnh (nhật ký ghi bằng R, không có tiền); thẻ chia sẻ (ẩn số tiền) và báo cáo PDF tháng | 09/01/2027 | 2 máy sửa cùng lúc, sync xong không mất dữ liệu |
| **v0.4 Kết nối MT5 & copier** | Đăng nhập tài khoản MT5 ngay trong app (mật khẩu trong Windows Credential Manager), app tự chạy terminal MT5 portable ẩn cho từng tài khoản và điều khiển qua gói Python `MetaTrader5` (không EA); lệnh tự vào nhật ký, popup ghi kế hoạch khi có lệnh mới; xem và quản lý lệnh trong app; copier nhiều tài khoản (cách tính lot, đổi symbol, copy ngược, lệnh chờ, sửa SL/TP, đóng một phần). Đặc tả đang chốt | — | Đăng nhập xong, lệnh đóng hiện trong app ≤ 5 giây không cần mở MT5 |
| **v1.0 Phát hành** | Bộ cài Windows (`nsh package`), tự cập nhật, macOS, kiểm thử E2E, tài liệu người dùng | 23/01/2027 | Cài mới đến lệnh đầu tiên trong app dưới 10 phút |

## Bản phát hành

| Bản | Ngày | Có gì | Tải |
|---|---|---|---|
| **0.4.1** | 23/12/2026 | **Trợ lý AI ghi được Lệnh bỏ lỡ**: gửi ảnh chart hay một câu để thêm, tìm, sửa, xoá lệnh bỏ lỡ; chuyển một lệnh qua lại giữa Lệnh và Lệnh bỏ lỡ kèm ghi chú và ảnh (bản cũ chỉ mất khi bấm "Xoá"). Trợ lý làm theo câu nói tắt, thiếu giờ, lot hay kết quả thì ghi phần đã biết thay vì hỏi lại, và ưu tiên lý do bỏ lỡ có sẵn. Xoá một lệnh bỏ lỡ xoá luôn các ảnh không còn chỗ nào dùng | [Release v0.4.1](https://github.com/DEVfancybear/tradelens/releases/tag/v0.4.1): `TradeLens-0.4.1-windows-x86_64.zip` và `TradeLens-macos.dmg` |
| **0.4.0** | 22/12/2026 | **Trợ lý AI** (tắt sẵn, bật ở Cài đặt; dùng gói ChatGPT, OpenAI API key hoặc Gemini API key): gửi ảnh chart hay một câu để ghi, sửa, xoá lệnh (thêm và sửa có "Hoàn tác", xoá phải xác nhận), hỏi về kết quả, tóm tắt tuần/tháng, nhận xét từng lệnh; chỉ gửi đi phần dữ liệu người dùng cho phép, không đặt hay sửa lệnh trên MT5. Lệnh đang mở nhập tay được; lệnh nhập tay không vào hoặc ra sau thời điểm hiện tại. Nút trang trước / trang sau, phím tắt, menu chuột phải ở bảng Lệnh, hỏi trước khi rời form chưa lưu. Tổng kết, Nguồn dữ liệu và Chi tiết lệnh đủ hai cột ở cỡ cửa sổ mặc định; hết chữ đè cột bên cạnh. NSH 0.10.1. Bản 0.3.6 tự cập nhật lên bản này | [Release v0.4.0](https://github.com/DEVfancybear/tradelens/releases/tag/v0.4.0): `TradeLens-0.4.0-windows-x86_64.zip` và `TradeLens-macos.dmg` |
| **0.3.6** | 10/12/2026 | Thêm/Sửa lệnh tay không còn trường bắt buộc: nhập gì lưu nấy (form trống thành lệnh hôm nay, không symbol), cần thì sửa sau. Lệnh mới vào đúng tài khoản đầu tiên cả khi form mở trước lúc dữ liệu đọc xong (trước đó rơi vào "Tài khoản nhập tay"). Bảng Lệnh hiện bàn tay trên mọi ô của hàng và nút sort, không còn hiện ở khoảng trống dưới hàng cuối. Lệnh vào đúng giá kế hoạch không còn bị ghi "trượt giá". NSH 0.9.0. Bản 0.3.5 tự cập nhật lên bản này | [Release v0.3.6](https://github.com/DEVfancybear/tradelens/releases/tag/v0.3.6): `TradeLens-0.3.6-windows-x86_64.zip` và `TradeLens-macos.dmg` |
| **0.3.5** | 03/12/2026 | Import file xlsx của MT5 đọc đúng số khi file có cột Cost của bản terminal mới (trước đó lãi/lỗ ra 0, số dư sai mà không báo lỗi); HTML và xlsx giờ đọc bố cục cột ở cùng một chỗ. Số tiền lớn (ví dụ +$399,703.50) ở ô Lịch, ô Tuần, bảng lệnh trong ngày và bảng Phân tích co chữ cho vừa thay vì chỉ còn dấu "+". Chữ của bảng trống không còn tối trên giao diện tối. Build dev nhẹ hơn (thư mục build từ 35 GB còn 14 GB). Bản 0.3.4 tự cập nhật lên bản này | [Release v0.3.5](https://github.com/DEVfancybear/tradelens/releases/tag/v0.3.5): `TradeLens-0.3.5-windows-x86_64.zip` và `TradeLens-macos.dmg` |
| **0.3.4** | 03/12/2026 | Import báo cáo MT5 HTML từ bản terminal mới đọc đúng số: các ô ẩn (cột Cost) từng làm lệch cột tiền, nên lãi/lỗ, khoản nạp và số dư sai (Tổng quan ra 0 lệnh thắng, -99.9%). Import lại cùng báo cáo không tạo lệnh trùng. R không còn tính từ SL đã dời về hoà vốn hoặc sang bên có lãi (trước ra hàng tỷ R). Xoá bản terminal MT5 thử lại khi Windows còn giữ file. NSH 0.8.0. Bản 0.3.3 tự cập nhật lên bản này | [Release v0.3.4](https://github.com/DEVfancybear/tradelens/releases/tag/v0.3.4): `TradeLens-0.3.4-windows-x86_64.zip` và `TradeLens-macos.dmg` |
| **0.3.3** | 30/11/2026 | Có bản macOS (bản universal, chưa ký: mở lần đầu bằng chuột phải › Open; kết nối MT5 trực tiếp không hỗ trợ trên Mac, dùng Import báo cáo MT5). "Đăng xuất" MT5 giữ tài khoản và mật khẩu đã lưu trong ô Terminal MT5, chọn lại thì tự điền mật khẩu; chỉ nút ✕ mới bỏ tài khoản. Thẻ số liệu ở Tổng kết mở các lệnh đứng sau con số, thẻ ở Lệnh bỏ lỡ lọc bảng. Lệnh bỏ lỡ chọn lại để sửa được, chip lý do không tràn cột. Tổng kết không nhảy khi bấm nhanh Tuần/Tháng. Xoá thuộc tính tự thêm ngay trong danh sách thuộc tính (nút đỏ cuối menu); thuộc tính có sẵn chỉ ẩn được. Danh sách ô chọn rộng theo tên dài nhất. Bản 0.3.2 tự cập nhật lên bản này | [Release v0.3.3](https://github.com/DEVfancybear/tradelens/releases/tag/v0.3.3): `TradeLens-0.3.3-windows-x86_64.zip` và `TradeLens-macos.dmg` |
| **0.3.2** | 29/11/2026 | Thẻ số liệu ở Tổng quan bấm được, mở các lệnh đứng sau con số (Max drawdown mở các lệnh của đợt sụt lớn nhất); ô và cột của "Giờ vào lệnh × thứ", "Theo thứ trong tuần", "Phân phối R" ở Phân tích và dòng "Vi phạm 30 ngày" ở Tài khoản & kỷ luật cũng mở các lệnh của chúng. Lọc lệnh Hoà. "Khung vào lệnh" trong kế hoạch thêm và xoá được. Risk lệnh không có SL tính bằng số tiền đã lỗ. Xoá mục checklist được lưu. Thẻ Hôm nay và Vi phạm 30 ngày ghi tên tài khoản. Ô Terminal MT5 liệt kê mỗi tài khoản đã đăng nhập một lần, có nút xoá; bỏ thẻ Script Python. Số trên thẻ hẹp thu nhỏ thay vì chỉ còn "-". Bản 0.3.1 tự cập nhật lên bản này | [Release v0.3.2](https://github.com/DEVfancybear/tradelens/releases/tag/v0.3.2): cùng bộ file như 0.1.0 (`TradeLens-0.3.2-windows-x86_64.zip`) |
| **0.3.1** | 28/11/2026 | Sửa lỗi mọi lệnh MT5 hiện hai lần: terminal chưa đăng nhập xong báo login `0` và lịch sử bị lưu thành tài khoản ma; giờ chỉ dữ liệu của đúng tài khoản được lưu, terminal được đọc lại thay vì khởi động lại, và login `0` không bao giờ được lưu, kể cả khi đồng bộ từ máy bản cũ. Nút "Xoá tài khoản" ở Tài khoản & kỷ luật để bỏ tài khoản ma (nhật ký, ghi chú ngày, tổng kết, lệnh bỏ lỡ, checklist chuyển sang tài khoản thật có cùng lệnh; các máy đồng bộ xoá theo; hãy cập nhật mọi máy trước khi xoá). Ô "Lưu mật khẩu" khi đăng nhập MT5. Chọn bản sao tài khoản ở Terminal MT5 chỉ điền số tài khoản và server. Bản 0.3.0 tự cập nhật lên bản này | [Release v0.3.1](https://github.com/DEVfancybear/tradelens/releases/tag/v0.3.1): cùng bộ file như 0.1.0 (`TradeLens-0.3.1-windows-x86_64.zip`) |
| **0.3.0** | 27/11/2026 | Song ngữ Anh/Việt (chọn ở Cài đặt, đổi ngay không cần khởi động lại); sửa đăng nhập MT5 lỗi "IPC timeout" (bản sao terminal nhận danh sách server của terminal đã vào server đó, báo lỗi bằng tiếng Việt), MT5 chạy ngầm cả lúc đăng nhập, thử lại giãn dần tới 10 phút, không bỏ lại terminal khi đăng nhập lỗi, chọn terminal có sẵn thì điền số tài khoản và server; tài khoản mới nhận quy tắc kỷ luật đang dùng, thẻ Quy tắc chọn được tài khoản, Kỷ luật hôm nay đo từng tài khoản trên số dư của nó; biểu đồ Balance & drawdown co trục theo dữ liệu; mọi dòng ở Phân tích (symbol, setup, tag, phiên, giờ, chiều, cảm xúc, lỗi) mở đúng các lệnh của nó; tìm kiếm theo symbol và ticket; cột Nhật ký ghi "Đã lưu"; màn Cài đặt hai cột cân; NSH 0.7.2. Bản 0.2.x tự cập nhật lên bản này | [Release v0.3.0](https://github.com/DEVfancybear/tradelens/releases/tag/v0.3.0): cùng bộ file như 0.1.0 (`TradeLens-0.3.0-windows-x86_64.zip`) |
| **0.2.1** | 26/11/2026 | Cài MetaTrader 5 tự động khi máy chưa có (bộ cài MetaQuotes có kiểm chữ ký, chép vào thư mục của app rồi gỡ bản ở Program Files), sửa đăng nhập MT5 lỗi "IPC timeout" / "IPC send failed", terminal của tài khoản khởi động với Algo Trading bật (hết lỗi 10027 khi đóng/sửa lệnh), thẻ tài khoản ẩn "Kết nối lại" khi đã kết nối và đổi "Xoá" thành "Đăng xuất", "Hiện trong thư mục" của trình xem ảnh mở được trên Windows. Bản 0.2.0 tự cập nhật lên bản này | [Release v0.2.1](https://github.com/DEVfancybear/tradelens/releases/tag/v0.2.1): cùng bộ file như 0.1.0 (`TradeLens-0.2.1-windows-x86_64.zip`) |
| **0.2.0** | 26/11/2026 | Tự cài Python riêng và gói MetaTrader5 khi máy chưa có, màn Tin quan trọng (tin đỏ tuần này của Forex Factory), chọn ngày bằng lịch ở Lịch P/L, bấm symbol/ngày ở Tổng quan mở trang lọc sẵn, thêm/xoá lựa chọn ngay ở ô chọn chip, Sao chép ảnh dán được vào Paint/Zalo/Telegram, sửa lỗi UI tìm thấy trên app thật. Bản 0.1.0 tự cập nhật lên bản này | [Release v0.2.0](https://github.com/DEVfancybear/tradelens/releases/tag/v0.2.0): cùng bộ file như 0.1.0 (`TradeLens-0.2.0-windows-x86_64.zip`) |
| **0.1.0** | 26/11/2026 | Bản Windows đầu tiên: nhật ký và phân tích (v0.1–v0.2), đám mây (v0.3), kết nối MT5 trực tiếp và quản lý lệnh (v0.4, chưa có copier), tự cập nhật | [Release v0.1.0](https://github.com/DEVfancybear/tradelens/releases/tag/v0.1.0): `TradeLens-setup.exe` (bộ cài), `TradeLens-0.1.0-windows-x86_64.zip` (gói app tự cập nhật dùng), `latest.json` + `.sig` |

Bộ cài chưa ký số nên Windows SmartScreen có thể cảnh báo (Thông tin thêm → Vẫn chạy). Trang giới thiệu
(`docs/index.html`, GitHub Pages) lấy bản mới nhất qua GitHub API; khi API lỗi, nút tải trỏ thẳng
`releases/latest/download/TradeLens-setup.exe`, nên bộ cài phải giữ tên đó.

## Tự cập nhật (làm sớm cho v1.0)

- Bản cài bằng `nsh package` tự kiểm tra bản mới 10 giây sau khi mở và mỗi 6 giờ (tắt ở Cài đặt › Về TradeLens ›
  "Tự động cập nhật", setting `update.auto = 0`), tải và kiểm tra bản mới ở nền, cài khi thoát app hoặc khi bấm
  "Khởi động lại để cập nhật". Theo cơ chế của NSH (`nsh-updater`, qua `crates/update`): manifest `latest.json` có chữ ký
  Ed25519 lấy từ `releases/latest/download/latest.json` của GitHub Releases (`"updater"` trong `app/nsh.json`).
  Bản chạy từ mã nguồn (`cargo run`, bản debug) chỉ kiểm tra khi bấm nút và chỉ trang phát hành, không thay exe.
- Phát hành: tăng `version` ở `Cargo.toml` (`[workspace.package]`) **và** `app/nsh.json` cho bằng nhau, rồi đẩy tag
  `v<version>` (vd. `v0.4.1`, không có tiền tố khác). `.github/workflows/release.yml` từ chối tag lệch phiên bản, build
  song song job `windows` (`nsh package --target windows`, ra `TradeLens-<version>-windows-x86_64.zip` và
  `TradeLens-setup.exe`) và job `macos` (`nsh package --target macos --arch universal`, ra `TradeLens.app` một file chạy
  cho cả chip Apple lẫn Intel, cùng một archive dưới hai tên `TradeLens-<version>-macos-aarch64.tar.gz` và
  `…-macos-x86_64.tar.gz` theo hai platform của updater, rồi đóng `TradeLens-macos.dmg`). Job `publish` gộp archive
  của cả hai vào **một** `latest.json` đã ký (`nsh update-manifest`, ra `latest.json`, `latest.json.sig`), kiểm có đủ
  `windows-x86_64`, `macos-aarch64`, `macos-x86_64`, rồi `gh release create`. Một nền tảng build hỏng thì không phát
  hành gì. Draft và prerelease không được app đề nghị. Chạy tay (Actions › Release › Run workflow) thì build, kiểm và
  ghi manifest nhưng không phát hành: dùng để thử bản macOS mà không cần tag.
- Khoá ký (đã làm 26/11/2026): `nsh keygen keys/update` tạo cặp khoá; `keys/update.pub` nằm ở `"updater": { "publicKey" }`
  của `app/nsh.json`, `keys/update.secret` ở secret `TRADELENS_UPDATE_SIGNING_KEY` của repo (thư mục `keys/` không vào
  git; giữ bản sao file secret ở nơi an toàn, mất nó thì các bản sau không ký được). App nhận chỉ `latest.json` có chữ ký
  của khoá này; workflow từ chối phát hành khi thiếu secret ký.
- Workflow đã chạy thật cho v0.1.0: trên runner Windows có Inno Setup nên `nsh package` ra cả `TradeLens-setup.exe`.
  Secret OAuth hiện có Google; chưa có `TRADELENS_MICROSOFT_CLIENT_ID` nên bản phát hành chưa đăng nhập OneDrive được.

## Bản macOS (làm sớm cho v1.0)

- Phát hành cùng bản Windows từ cùng tag (xem "Tự cập nhật"). Cần macOS 14 trở lên (mức tối thiểu của NSH). Người dùng
  tải `releases/latest/download/TradeLens-macos.dmg`, kéo app vào Applications; hướng dẫn mở lần đầu ở README.
- Kết nối MT5 trực tiếp chỉ chạy trên Windows (gói Python `MetaTrader5` không có cho macOS). Trên Mac, thẻ Kết nối MT5
  báo "không hỗ trợ trên macOS" (`mt5.notice.not_on_macos`, `mt5_connect.blocked.not_on_macos`), chỉ sang Import báo
  cáo MT5, và không hiện nút kiểm tra/cài đặt. Token đám mây và mật khẩu nằm trong Keychain (`Env::token_store`).
- **Ký và notarize (chưa có chứng chỉ):** không có secret Apple thì `nsh package` ký ad hoc, workflow vẫn phát hành và
  cảnh báo; Gatekeeper chặn lần mở đầu, người dùng phải cho phép một lần (README). Bản cập nhật tự động vẫn chạy: updater
  chỉ đòi `codesign` chấp nhận chữ ký, chữ ký ad hoc đạt. Để Gatekeeper mở thẳng, chủ tài khoản Apple Developer Program
  (99 USD/năm) tạo các secret của repo:
  - `APPLE_CERTIFICATE`: chứng chỉ **Developer ID Application** kèm khoá riêng, xuất từ Keychain Access thành `.p12`,
    lưu dạng base64 (`base64 -i certificate.p12 | pbcopy`); `APPLE_CERTIFICATE_PASSWORD`: mật khẩu của file `.p12`.
    Có hai secret này thì workflow nhập chứng chỉ vào keychain tạm, `nsh package --sign "Developer ID Application: …"`
    (Hardened Runtime, timestamp) và ký `.dmg`.
  - `APPLE_ID` (Apple ID của tài khoản developer), `APPLE_TEAM_ID` (Team ID 10 ký tự, ở developer.apple.com ›
    Membership), `APPLE_APP_PASSWORD` (mật khẩu dành riêng cho ứng dụng, tạo ở account.apple.com › Đăng nhập và bảo
    mật). Có thêm ba secret này thì app được notarize (`scripts/notarize-macos.sh`, `xcrun notarytool`), staple, đóng
    lại archive cập nhật từ app đã staple, rồi `.dmg` cũng được notarize và staple. Thiếu thì chỉ ký, cảnh báo, không
    notarize.
  - Có chứng chỉ rồi thì sửa đoạn "chưa được Apple ký" trong README.
- Chưa kiểm trên máy Mac thật: build universal của app Rust, chạy app, tự cập nhật từ bản ad hoc sang bản sau.

## Đã làm trong v0.4: kết nối MT5 (copier chưa làm)

- **Kết nối** (`crates/mt5`): mỗi tài khoản một bản MT5 portable chép từ terminal đã cài
  (`%APPDATA%\vn.dat.tradelens\mt5\terminals\<login>@<server>`), chạy ẩn bằng worker
  `python/tradelens_worker.py` (gói `MetaTrader5`, nói chuyện với app bằng JSON từng dòng qua stdin/stdout). Mỗi tài
  khoản một luồng `Link`: đăng nhập, đọc deal và lệnh đang mở mỗi 2 giây, tự kết nối lại sau 30 giây khi mất kết nối,
  dừng hẳn khi server từ chối mật khẩu. Deal ghi thẳng vào DB với `source = mt5`.
- **Thẻ "Kết nối MT5"** ở Nguồn dữ liệu: kiểm tra Python 3 và gói MetaTrader5 (nút "Cài gói MetaTrader5" chạy
  `pip install --user`), chọn terminal tìm được (theo `origin.txt` của thư mục dữ liệu MT5 và `Program Files`) hoặc
  chọn `terminal64.exe`; đăng nhập số tài khoản / mật khẩu / server; tài khoản chỉ được lưu (setting `mt5.accounts`,
  mật khẩu trong Windows Credential Manager) sau lần đăng nhập đầu thành công và tự kết nối khi mở app; danh sách lệnh
  đang mở; "Kết nối lại", "Xoá" (xoá cả bản terminal riêng).
- **Tự cài Python** (`crates/mt5/src/runtime.rs`, sau 0.1.0): nút "Đăng nhập" chỉ bật khi đã có Python kèm gói và một
  terminal MT5 (dòng chữ cạnh nút nói còn thiếu gì); máy chưa có Python thì nút "Cài Python tự động" (tài khoản đã lưu: tự
  động khi mở app) tải gói embeddable Python 3.14.10 của python.org (12,6 MB) vào `%APPDATA%\vn.dat.tradelens\mt5\runtime\python`,
  bật `site`, giải nén wheel pip 26.3, rồi `pip install --require-hashes --only-binary=:all: --no-deps` MetaTrader5 5.0.6231
  và numpy 2.5.5. Mọi file đều ghim kích thước hoặc SHA-256 trong `runtime::Source::official` (lấy từ API của python.org và
  PyPI); tải bằng kho chứng chỉ của Windows (chạy được sau proxy công ty hay antivirus kiểm HTTPS). Không cần quyền admin,
  không đổi `PATH`. Python riêng hỏng hoặc khác phiên bản (file `.tradelens-python`) thì được cài lại; máy có Python thiếu
  gói thì chỉ cài gói (`--user`). App chỉ dò Python khi có tài khoản đã lưu hoặc khi mở thẻ Kết nối MT5.
  Đổi phiên bản: sửa `Source::official` và `VERSION`.
- **Lệnh mới → popup kế hoạch** (tắt bằng công tắc "Hỏi kế hoạch khi có lệnh mới", setting `mt5.plan_prompt = 0`).
- **Quản lý lệnh** (`pages/position.rs`): sửa SL/TP, đóng toàn bộ hoặc một phần (hỏi trước), mở từ thẻ kết nối và từ nút
  "Quản lý lệnh" ở chi tiết lệnh đang mở.
- Chế độ thử: `TRADELENS_MT5=memory` hoặc setting `mt5.mode = memory` dùng broker giả trong bộ nhớ (test màn hình).
- **Tin quan trọng** (`pages/news.rs`, `app/src/news.rs`): tin đỏ (impact High) trong lịch tuần của Forex Factory, lấy từ
  feed công khai `ff_calendar_thisweek.json` khi mở app (nếu lần tải cuối đã quá 30 phút), mỗi 30 phút và khi bấm
  "Tải lại"; lưu theo tuần ở `news_events` (không sync), tải lỗi thì giữ bản cũ và báo lỗi. Feed không có số Actual
  và chỉ có tuần hiện tại. Setting `news.url` (hoặc `TRADELENS_NEWS_URL`) đổi địa chỉ, `off` để tắt.
- **Còn lại của v0.4:** copier nhiều tài khoản (cách tính lot, đổi symbol, copy ngược, lệnh chờ, chốt an toàn) — chờ chốt
  đặc tả với người dùng; kiểm tra trên MT5 thật (máy dev chưa có Python và MT5).

## Trợ lý AI (22/12/2026)

- **Ba cách kết nối**, chọn ở Cài đặt, tắt sẵn: đăng nhập bằng gói ChatGPT, OpenAI API key, Gemini API key.
- **Màn Trợ lý AI** (`pages/assistant.rs`): gửi ảnh chart (kéo thả, dán, chọn file) để ghi lệnh, sửa, xoá, hỏi về kết quả.
  Thêm và sửa có "Hoàn tác"; xoá phải bấm xác nhận trên thẻ.
- **Lệnh bỏ lỡ (23/12/2026):** bảo trợ lý thì ảnh hay câu nói được ghi vào Lệnh bỏ lỡ; tìm, sửa, xoá, và chuyển qua lại giữa
  Lệnh và Lệnh bỏ lỡ kèm ghi chú và ảnh. Lời dặn cho model đặt yêu cầu của người dùng lên trên mọi thói quen mặc định.
- **Tóm tắt tuần / tháng** ở Tổng kết và **nhận xét từng lệnh** ở chi tiết lệnh; chèn vào tổng kết hoặc ghi chú khi người dùng bấm.
- **Lệnh đang mở nhập tay:** công tắc "Lệnh đang mở" ở Nhập lệnh, vì ảnh gửi lên thường là lệnh chưa đóng.
- Thử không cần tài khoản: setting `ai.url` trỏ tới một máy chủ giả; `TRADELENS_KEYRING` đổi tên ngăn khoá của bản thử.

## Đã làm trong v0.3

- **Sync nhiều máy** (`crates/cloud`, `crates/core::sync`): nhật ký thay đổi theo từng trường, gộp theo lần sửa mới nhất,
  snapshot hằng tuần, khôi phục sang máy mới; Google Drive `appDataFolder` và OneDrive `approot` qua OAuth + PKCE.
- **Màn Đăng nhập & sync** (`app/src/pages/cloud.rs`, `app/src/cloud.rs`): đăng nhập/đăng xuất, Sync ngay, tự động mỗi
  15 phút và khi đóng app, danh sách thiết bị, "Khôi phục sang máy này"; chế độ thử `TRADELENS_CLOUD=memory`.
- **Import Notion**: API (token trong kho khoá), file `.zip` kèm ảnh, nhận diện cột theo nội dung (không theo tên cột),
  nhật ký ghi bằng R (không có tiền: `Deal::result_r`, thống kê theo R).
- **Chia sẻ**: thẻ ảnh (ẩn số tiền) và báo cáo PDF tháng.

## Để sau (chưa xếp lịch)

- Trợ lý AI: cuộc trò chuyện chưa lưu qua lần mở app sau.
- Mã hoá đầu cuối bằng passphrase, dọn file `changes/` cũ, Dropbox (xem `docs/cloud-sync.md`).

## Thay đổi 23/11/2026: bỏ EA và bridge

EA `TradeLensSync`, crate `tradelens-bridge` (HTTP 127.0.0.1:7878, token) và `docs/sync-api.md` đã xoá
để không phải bảo trì; thay bằng kết nối trực tiếp của v0.4. Cho tới đó lệnh vào app bằng import báo
cáo HTML/XLSX hoặc file JSON của `python/tradelens_sync.py --out`. Bỏ luôn ảnh chart EA tự chụp (ảnh
chỉ còn thêm tay); popup ghi kế hoạch chỉ mở từ chi tiết lệnh cho tới v0.4. Các dòng về EA/bridge ở
dưới là lịch sử.

## Việc của v0.1, theo thứ tự

1. `core::db`: accounts, upsert_batch, deals, journal, rules, checklist, day notes (+ test).
2. `core::import`: đọc bảng HTML/XLSX, bộ file mẫu MT5 trong `crates/core/tests/fixtures/`.
3. `bridge::server`: route, token, upsert, revision; test bằng HTTP thật trên cổng ngẫu nhiên.
4. EA `Json.mqh` + `OnTimer`, Python `account_info`.
5. App: store đọc DB qua `blocking`, tải lại khi revision đổi; trang Lệnh (data_table), chi tiết lệnh, Tổng quan (plot).

## Việc nhật ký nâng cao (v0.2), theo thứ tự

Phần lõi đã có trong `crates/core` (model, migration 0003–0008, test); còn lại là truy vấn và màn hình.

1. Form tuỳ biến: `FormLayout` + `FieldDef` → `property_list`; màn Tuỳ biến form (`form-editor`), đổi kiểu qua `form::convert` có xác nhận.
2. Chi tiết lệnh: kế hoạch vs thực tế (`journal::review`), hạng setup, lý do thoát (EA gợi ý từ `DEAL_REASON`), gallery nhiều ảnh (`attachments::import`).
3. Popup ghi kế hoạch (`entry-plan-prompt`), mở bằng "Viết kế hoạch" ở chi tiết lệnh (EA đã bỏ nên không còn sự kiện lệnh vừa mở và không có "Ghi sau").
4. Playbook (`playbook`) và `metrics::mistake_cost` trên Phân tích.
5. Lệnh bỏ lỡ (`missed-trades`), tổng kết tuần/tháng + hàng chờ (`review`), tìm kiếm FTS5 (`search`).
