<p align="center">
  <img src="app/icon/png/icon-256.png" alt="TradeLens" width="112" height="112">
</p>

<h1 align="center">TradeLens</h1>

<p align="center">
  <b>Nhật ký giao dịch cho trader MetaTrader 5</b><br>
  <b>A trading journal for MetaTrader 5 traders</b>
</p>

<p align="center">
  <a href="https://github.com/DEVfancybear/tradelens/releases/latest/download/TradeLens-setup.exe">Tải cho Windows / Download for Windows</a> ·
  <a href="https://github.com/DEVfancybear/tradelens/releases/latest/download/TradeLens-macos.dmg">Tải cho macOS / Download for macOS</a> ·
  <a href="https://github.com/DEVfancybear/tradelens/releases">Phiên bản / Releases</a> ·
  <a href="https://devfancybear.github.io/tradelens/">Trang giới thiệu / Website</a>
</p>

<p align="center">
  <a href="#tiếng-việt">Tiếng Việt</a> · <a href="#english">English</a>
</p>

<p align="center">
  <img src="docs/assets/screens/overview-vi.png" alt="Màn Tổng quan của TradeLens">
</p>

---

## Tiếng Việt

TradeLens tự lấy lệnh từ tài khoản MT5, gom thành từng giao dịch, tính thống kê và giúp bạn ghi lại vì sao vào lệnh,
đã làm đúng kế hoạch chưa, và rút ra bài học gì. Mục tiêu là biến lịch sử giao dịch thành thứ bạn có thể học từ đó,
thay vì chỉ là một bảng số.

App chạy trên Windows và macOS, dữ liệu nằm trên máy của bạn và có thể đồng bộ qua Google Drive của chính bạn. Giao diện
tiếng Việt và tiếng Anh, tối hoặc sáng, đổi ngay trong Cài đặt.

### Lệnh tự vào nhật ký

- **Kết nối MT5 ngay trong app** (Windows): nhập số tài khoản, mật khẩu và server; lệnh đã đóng hiện trong nhật ký sau
  vài giây, không cần mở MetaTrader hay cài EA. Theo dõi nhiều tài khoản cùng lúc.
- **Quản lý lệnh đang mở**: sửa SL/TP, đóng toàn bộ hoặc một phần ngay trong app.
- **Import báo cáo MT5** (HTML, XLSX) bằng cách kéo thả. Import lại cùng báo cáo không tạo lệnh trùng.
- **Chuyển nhật ký cũ từ Notion** qua API, file zip kèm ảnh hoặc CSV; app tự nhận ra từng cột.
- **Nhập tay**, kể cả lệnh còn đang mở. Không có trường bắt buộc: biết gì ghi nấy, bổ sung sau.

### Trợ lý AI

Trợ lý tắt sẵn; bật trong Cài đặt nếu bạn muốn dùng, bằng gói ChatGPT, OpenAI API key hoặc Gemini API key của bạn.

- **Gửi ảnh chart hoặc một câu** để ghi, sửa hay xoá lệnh và lệnh bỏ lỡ. Thêm và sửa có nút **Hoàn tác**; xoá chỉ xảy ra
  khi bạn xác nhận.
- **Hỏi về kết quả của mình**, ví dụ "Lỗi nào làm tôi mất nhiều R nhất 30 ngày qua?". Câu trả lời tính từ chính nhật ký
  của bạn.
- **Tóm tắt tuần hoặc tháng** ở Tổng kết và **nhận xét từng lệnh** ở Chi tiết lệnh.
- Trợ lý chỉ ghi vào nhật ký, không đặt, sửa hay đóng lệnh trên MT5. AI có thể đọc sai ảnh, nên hãy xem lại số vừa ghi.

### Hiểu mình giao dịch thế nào

- **Tổng quan**: lợi nhuận, tỉ lệ thắng, profit factor, kỳ vọng, đường balance và drawdown. Bấm vào con số để mở các lệnh
  tạo nên nó.
- **Lịch P/L**: kết quả từng ngày trong tháng, bấm vào một ngày để xem các lệnh của ngày đó.
- **Phân tích** theo symbol, setup, tag, phiên, giờ, chiều Buy/Sell, cảm xúc và lỗi hay mắc, kèm cái giá của từng lỗi; mỗi
  dòng mở thẳng ra các lệnh của nó.
- **Tìm kiếm** (`Ctrl+K`) toàn văn qua lệnh, ghi chú và nhật ký, gõ không dấu cũng ra.

### Ghi nhật ký có chiều sâu

- **Kế hoạch lúc vào vs thực tế**: khi có lệnh mới, app hỏi kế hoạch (lý do vào, SL/TP dự kiến); sau đó so với cách
  lệnh thực sự diễn ra.
- **Nhật ký từng lệnh**: setup, hạng setup, điểm thực thi, cảm xúc, lý do thoát, lỗi mắc phải và cái giá của lỗi đó,
  kèm nhiều ảnh chart.
- **Form tuỳ biến** kiểu Notion: tự thêm trường bạn muốn theo dõi.
- **Nhật ký ngày**, **tổng kết tuần/tháng** với hàng chờ những lệnh chưa xem lại, và mẫu ghi chú dùng lại được.
- **Playbook**: mô tả từng setup của bạn và xem setup nào thực sự hiệu quả.
- **Lệnh bỏ lỡ**: ghi lại cơ hội đã thấy mà không vào, để biết mình bỏ qua bao nhiêu.

### Giữ kỷ luật

- **Quy tắc riêng cho từng tài khoản** (lỗ tối đa trong ngày, số lệnh tối đa trong ngày, rủi ro mỗi lệnh, chuỗi thua
  liên tiếp, mục tiêu ngày), app đánh dấu khi vi phạm.
- **Checklist trước khi vào lệnh** và thẻ "Kỷ luật hôm nay".
- **Tin quan trọng**: tin đỏ trong tuần từ lịch Forex Factory và đếm ngược tới tin kế tiếp, để không vào lệnh ngay trước
  tin lớn.

### Đồng bộ và chia sẻ

- **Đồng bộ nhiều máy** qua Google Drive của bạn: tự động mỗi 15 phút và khi đóng app, sửa trên hai máy cùng lúc không
  mất dữ liệu; khôi phục toàn bộ sang máy mới. OneDrive chưa bật trong bản phát hành.
- **Thẻ chia sẻ kết quả** (có thể ẩn số tiền, chỉ hiện R) và **báo cáo PDF** theo tháng.

### Quyền riêng tư

- Dữ liệu giao dịch và nhật ký nằm trên máy của bạn. TradeLens không có máy chủ riêng; khi bật đồng bộ, dữ liệu đi thẳng
  tới Google Drive của bạn.
- Trợ lý AI tắt sẵn. Khi bật, mỗi câu hỏi gửi thẳng tới OpenAI hoặc Google: tin nhắn, ảnh bạn đính kèm và phần nhật ký cần
  để trả lời. Ghi chú và số tiền chỉ được gửi khi bạn bật riêng từng mục; về tài khoản MT5 chỉ gửi tên server và 3 số cuối.
- Mật khẩu MT5 chỉ được lưu khi bạn chọn **Lưu mật khẩu**. Mật khẩu, API key và phiên đăng nhập nằm trong kho mật khẩu của
  hệ điều hành, không nằm trong file dữ liệu.
- Xem thêm [Chính sách quyền riêng tư](docs/privacy.md) và [Điều khoản sử dụng](docs/terms.md).

### Cài đặt

- Windows 10/11, 64-bit. Tải bộ cài ở trên và chạy.
- Bộ cài chưa ký số: nếu Windows SmartScreen cảnh báo, chọn **Thông tin thêm** → **Vẫn chạy**.
- App tự kiểm tra và tải bản mới, cài khi khởi động lại (có thể tắt trong Cài đặt).
- Kết nối MT5 trực tiếp cần Python và MetaTrader 5; máy thiếu thứ nào, app có nút cài thứ đó. Python là bản riêng của
  app, không cần quyền quản trị; khi cài MetaTrader 5, Windows sẽ hỏi xin phép.

#### macOS

- macOS 14 (Sonoma) trở lên, chạy được cả Mac chip Apple (M1 trở lên) lẫn Mac chip Intel.
- Tải `TradeLens-macos.dmg` ở trên, mở file, kéo **TradeLens** vào thư mục **Applications**. Chạy app từ Applications
  (không chạy thẳng trong cửa sổ của file `.dmg`), nếu không app không tự cập nhật được.
- Bản cho Mac chưa được Apple ký và kiểm duyệt (notarize), nên lần đầu mở macOS sẽ chặn:
  - macOS 15 (Sequoia) trở lên: mở TradeLens, khi macOS báo không xác minh được thì bấm **Xong**; vào **Cài đặt hệ
    thống** → **Quyền riêng tư & Bảo mật**, kéo xuống dưới, bấm **Vẫn mở** cạnh dòng nói về TradeLens rồi xác nhận
    bằng mật khẩu máy.
  - macOS 14 (Sonoma): giữ phím Control và bấm vào TradeLens trong Applications (hoặc chuột phải), chọn **Mở**, rồi
    **Mở** lần nữa.
  - Hoặc trong Terminal: `xattr -dr com.apple.quarantine /Applications/TradeLens.app`, rồi mở app như thường.
  - Chỉ cần làm một lần; các bản cập nhật sau app tự cài.
- Kết nối MT5 trực tiếp chưa có trên Mac: gói Python `MetaTrader5` của MetaQuotes chỉ chạy trên Windows. Trên Mac,
  xuất báo cáo trong MetaTrader 5 (**History** → **Report**) rồi dùng **Import báo cáo MT5** ở Nguồn dữ liệu. Nhập
  tay, nhật ký, phân tích và đồng bộ đám mây chạy như trên Windows; thông tin đăng nhập được giữ trong Keychain.

---

## English

TradeLens pulls your trades straight from your MT5 accounts, groups them into trades, computes your statistics, and
helps you write down why you entered, whether you followed your plan, and what you learned. The aim is to turn your
trading history into something you can learn from, not just a table of numbers.

It is a desktop app for Windows and macOS. Your data stays on your computer and can sync through your own Google Drive.
The interface comes in English and Vietnamese, dark or light, and switches at once in Settings.

<p align="center">
  <img src="docs/assets/screens/overview-en.png" alt="The TradeLens overview screen">
</p>

### Trades land in your journal on their own

- **Connect MT5 inside the app** (Windows): enter your account number, password and server; closed trades show up in your
  journal within seconds, with no MetaTrader window to keep open and no EA to install. Follow several accounts at once.
- **Manage open positions**: move SL/TP, close all or part of a position from the app.
- **Import MT5 reports** (HTML, XLSX) by drag and drop. Importing the same report again creates no duplicates.
- **Bring your old journal over from Notion** through its API, a zip export with pictures, or CSV; the app works out what
  each column is.
- **Enter trades by hand**, including ones that are still open. No field is required: write what you know, add the rest
  later.

### AI assistant

The assistant is off by default. Turn it on in Settings if you want it, with your own ChatGPT plan, OpenAI API key or
Gemini API key.

- **Send a chart or a sentence** to record, edit or delete a trade or a missed trade. Adding and editing come with
  **Undo**; nothing is deleted until you confirm.
- **Ask about your results**, for example "Which mistake cost me the most R in the last 30 days?". Answers are worked out
  from your own journal.
- **Summaries of the week or month** in Review, and **comments on a single trade** in Trade detail.
- It only writes to your journal: it never places, changes or closes orders on MT5. AI can misread a picture, so check what
  it recorded.

### See how you really trade

- **Overview**: net profit, win rate, profit factor, expectancy, balance curve and drawdown. Click a figure to open the
  trades behind it.
- **P/L calendar**: each day of the month at a glance; click a day to see its trades.
- **Analytics** by symbol, setup, tag, session, hour, direction, emotion and recurring mistakes, with what each mistake cost
  you; every row opens its trades.
- **Full-text search** (`Ctrl+K`) across trades, notes and journals.

### Journal with depth

- **Plan vs. reality**: when a new trade opens, the app asks for your plan (reason, intended SL/TP), then compares it
  with how the trade actually played out.
- **Per-trade journal**: setup, setup grade, execution score, emotions, exit reason, mistakes and what they cost, plus
  several chart screenshots.
- **Custom forms**, Notion-style: add the fields you want to track.
- **Daily journal**, **weekly and monthly reviews** with a queue of trades still to review, and reusable note templates.
- **Playbook**: describe each of your setups and see which ones actually work.
- **Missed trades**: log the opportunities you saw but did not take, to know what you leave on the table.

### Stay disciplined

- **Rules per account** (daily loss limit, daily trade limit, risk per trade, losing streak, daily target); the app flags
  every breach.
- **Pre-trade checklist** and a "Today's discipline" card.
- **Key news**: this week's red-folder events from the Forex Factory calendar with a countdown to the next one, so you don't
  walk into a big release.

### Sync and share

- **Sync across computers** through your own Google Drive: every 15 minutes and when you close the app; edits made on two
  machines at once are merged without losing data; restore everything on a new computer. OneDrive is not enabled in the
  released builds yet.
- **Share cards** (amounts can be hidden to show only R) and a **monthly PDF report**.

### Privacy

- Your trades and journal stay on your computer. TradeLens has no server of its own; when sync is on, data goes straight to
  your own Google Drive.
- The AI assistant is off by default. When it is on, each question goes straight to OpenAI or Google: your message, the
  pictures you attach and the part of the journal needed to answer. Notes and money amounts are sent only if you switch each
  of them on; of your MT5 account, only the server name and the last 3 digits are sent.
- Your MT5 password is saved only if you tick **Remember password**. Passwords, API keys and sign-ins are kept in the operating
  system's credential store, not in the data file.
- See the [Privacy policy](docs/privacy.md) and [Terms of use](docs/terms.md) (in Vietnamese).

### Install

- Windows 10/11, 64-bit. Download the installer above and run it.
- The installer is not code-signed yet: if Windows SmartScreen warns you, choose **More info** → **Run anyway**.
- The app checks for and downloads new versions on its own and installs them on restart (you can turn this off in
  Settings).
- Connecting MT5 directly needs Python and MetaTrader 5; if either is missing, the app has a button to install it. Python is
  a private copy for the app and needs no admin rights; Windows asks for permission when MetaTrader 5 is installed.

#### macOS

- macOS 14 (Sonoma) or later, on Apple silicon (M1 and later) and Intel Macs alike.
- Download `TradeLens-macos.dmg` above, open it and drag **TradeLens** into **Applications**. Run the app from
  Applications (not from the disk image's window), or it cannot update itself.
- The Mac app is not signed and notarized by Apple yet, so macOS blocks it the first time:
  - macOS 15 (Sequoia) or later: open TradeLens; when macOS says it cannot be verified, click **Done**. Go to **System
    Settings** → **Privacy & Security**, scroll down, click **Open Anyway** next to the line about TradeLens and confirm
    with your Mac's password.
  - macOS 14 (Sonoma): Control-click (or right-click) TradeLens in Applications, choose **Open**, then **Open** again.
  - Or in Terminal: `xattr -dr com.apple.quarantine /Applications/TradeLens.app`, then open the app as usual.
  - You only do this once; the app installs later versions itself.
- The direct MT5 connection is not available on a Mac: MetaQuotes' `MetaTrader5` Python package only runs on Windows.
  On a Mac, export a report in MetaTrader 5 (**History** → **Report**) and use **Import MT5 report** in Data sources.
  Manual entry, the journal, analytics and cloud sync work as on Windows; sign-ins are kept in the Keychain.

---

## Ảnh chụp / Screenshots

Chụp từ bản 0.4.0 với dữ liệu mẫu; bấm vào ảnh để xem cỡ đầy đủ.
Taken from version 0.4.0 with sample data; click a picture for full size.

| Tiếng Việt | English |
|---|---|
| **Trợ lý AI**<br><img src="docs/assets/screens/assistant-vi.png" alt="Trợ lý AI"> | **AI assistant**<br><img src="docs/assets/screens/assistant-en.png" alt="AI assistant"> |
| **Lệnh**<br><img src="docs/assets/screens/trades-vi.png" alt="Lệnh"> | **Trades**<br><img src="docs/assets/screens/trades-en.png" alt="Trades"> |
| **Chi tiết lệnh và nhật ký**<br><img src="docs/assets/screens/trade-detail-vi.png" alt="Chi tiết lệnh và nhật ký"> | **Trade detail and journal**<br><img src="docs/assets/screens/trade-detail-en.png" alt="Trade detail and journal"> |
| **Lịch P/L**<br><img src="docs/assets/screens/calendar-vi.png" alt="Lịch P/L"> | **P/L calendar**<br><img src="docs/assets/screens/calendar-en.png" alt="P/L calendar"> |
| **Phân tích**<br><img src="docs/assets/screens/analytics-vi.png" alt="Phân tích"> | **Analytics**<br><img src="docs/assets/screens/analytics-en.png" alt="Analytics"> |
| **Tổng kết tháng**<br><img src="docs/assets/screens/review-vi.png" alt="Tổng kết tháng"> | **Monthly review**<br><img src="docs/assets/screens/review-en.png" alt="Monthly review"> |
| **Tin quan trọng**<br><img src="docs/assets/screens/news-vi.png" alt="Tin quan trọng"> | **Key news**<br><img src="docs/assets/screens/news-en.png" alt="Key news"> |
| **Playbook**<br><img src="docs/assets/screens/playbook-vi.png" alt="Playbook"> | **Playbook**<br><img src="docs/assets/screens/playbook-en.png" alt="Playbook"> |

## Giấy phép / License

[MIT](LICENSE) © 2026 DEVfancybear
