---
title: Chính sách quyền riêng tư · Privacy policy — TradeLens
---

# Chính sách quyền riêng tư

*Cập nhật: 22/12/2026. Bản tiếng Anh ở [cuối trang](#privacy-policy).*

TradeLens là ứng dụng máy tính. **Không có server TradeLens**: app không gửi dữ liệu của bạn cho chúng tôi.
Dữ liệu chỉ rời máy bạn khi bạn tự bật một dịch vụ ở dưới: đồng bộ (Google Drive, OneDrive) hoặc trợ lý AI
(OpenAI, Google Gemini).

## Dữ liệu app giữ

- Nhật ký, lệnh, playbook, ảnh và cài đặt nằm trong thư mục dữ liệu của app trên máy bạn.
- Token đăng nhập (Google, Microsoft, Notion, ChatGPT) và API key của trợ lý AI nằm trong kho khoá của hệ điều hành (Windows Credential Manager,
  macOS Keychain), không nằm trong file dữ liệu.

## Dữ liệu người dùng Google

Khi bạn bấm "Đăng nhập với Google", app xin các quyền sau, và chỉ dùng chúng như dưới đây:

| Quyền | Dùng để |
|---|---|
| `openid`, `email`, `profile` | Hiện tài khoản nào đang đăng nhập (tên, email) trên màn "Đăng nhập & sync". |
| `drive.appdata` | Đọc và ghi bản đồng bộ nhật ký trong **thư mục ẩn riêng của TradeLens** trên Google Drive của bạn. App không thấy, không đọc, không sửa file nào khác trên Drive. |

- Dữ liệu đi thẳng từ máy bạn tới Google; không qua server nào khác.
- App không chia sẻ, bán hay chuyển dữ liệu người dùng Google cho bất kỳ ai, không dùng nó cho quảng cáo, và
  không dùng nó để huấn luyện mô hình AI.
- Việc TradeLens dùng và chuyển thông tin nhận từ Google API tuân theo
  [Google API Services User Data Policy](https://developers.google.com/terms/api-services-user-data-policy),
  kể cả các yêu cầu Limited Use.

OneDrive (tài khoản Microsoft) được dùng y như vậy: chỉ thư mục riêng của app (`approot`).

## Notion

Nếu bạn nhập dữ liệu từ Notion, app dùng token tích hợp do bạn tạo để đọc các database bạn đã chia sẻ cho nó,
rồi lưu kết quả vào máy bạn.

## Trợ lý AI

Trợ lý AI **tắt sẵn**. Khi bạn bật nó ở Cài đặt và chọn một dịch vụ, app gửi thẳng từ máy bạn tới dịch vụ đó
(OpenAI với "Gói ChatGPT" và "OpenAI API", Google với "Gemini API"), và chỉ khi bạn gửi tin nhắn, bấm "Tạo tóm
tắt" hoặc "Nhận xét lệnh này":

| Gửi | Khi nào |
|---|---|
| Tin nhắn và ảnh bạn gửi trong cuộc trò chuyện | Luôn luôn. Ảnh được gửi nguyên vẹn, kể cả tên tài khoản hiện trên ảnh. |
| Lệnh liên quan tới câu hỏi: symbol, chiều, giá, SL/TP, thời gian, R, setup và hạng của nó, tag, lỗi, cảm xúc trước và sau, bối cảnh thị trường, lý do thoát, số sao, có theo kế hoạch hay không, có ghi chú hay không | Luôn luôn. |
| Lệnh bỏ lỡ liên quan tới câu hỏi: symbol, chiều, giá, SL/TP, thời điểm, giá sau đó, R nếu đã vào, setup, lý do không vào, có ghi chú hay không | Luôn luôn. |
| Thống kê theo R và phần trăm, điểm kỷ luật, số lệnh bỏ lỡ và R nếu đã vào; tên các tuỳ chọn, setup trong nhật ký | Luôn luôn. |
| Tên server và 3 số cuối của số tài khoản, để phân biệt các tài khoản | Luôn luôn. |
| Ảnh chart của lệnh (tối đa hai ảnh) | Khi bạn bấm "Nhận xét lệnh này". |
| Ghi chú của lệnh và lệnh bỏ lỡ, luận điểm vào lệnh, nhật ký ngày, mô tả và quy tắc của setup | Chỉ khi bật "Cho AI đọc ghi chú". |
| Số tiền lãi lỗ và khối lượng | Chỉ khi bật "Cho AI xem số tiền". |

- App không gửi tên hay số tài khoản MT5 đầy đủ, mật khẩu, và token của các dịch vụ khác.
- Mỗi câu hỏi gửi kèm phần đã nói trước đó của cuộc trò chuyện. Khi bạn tắt một mục chia sẻ hoặc đổi dịch vụ, phần cũ
  không được gửi nữa.
- Cuộc trò chuyện chỉ nằm trong bộ nhớ của app và mất khi đóng app hoặc bấm "Cuộc trò chuyện mới". Ảnh bạn dán (Ctrl+V)
  được ghi tạm vào thư mục tạm của hệ điều hành; app xoá các ảnh cũ hơn một ngày ở lần dán sau.
- Dịch vụ xử lý dữ liệu nhận được theo điều khoản của họ:
  [OpenAI](https://openai.com/policies/privacy-policy/), [Gemini API](https://ai.google.dev/gemini-api/terms).
  Với gói Gemini miễn phí, Google có thể dùng nội dung để cải thiện sản phẩm và có người xem qua.
- Dữ liệu người dùng Google nhận từ Google Drive không được gửi cho trợ lý AI với tư cách đó: trợ lý chỉ đọc
  nhật ký trên máy bạn, theo yêu cầu của bạn.

## Xoá dữ liệu và thu hồi quyền

- Bấm "Đăng xuất" trong app: token bị xoá khỏi máy (với Google và ChatGPT, app còn thu hồi token).
- Bấm "Xoá khoá" ở Cài đặt → Trợ lý AI: API key bị xoá khỏi máy.
- Thu hồi quyền bất cứ lúc nào ở [myaccount.google.com/permissions](https://myaccount.google.com/permissions).
- Xoá bản đồng bộ trên Drive: Google Drive → Cài đặt → Quản lý ứng dụng → TradeLens → "Xoá dữ liệu ứng dụng ẩn".
- Xoá dữ liệu trên máy: gỡ app và xoá thư mục dữ liệu của nó.

## Liên hệ

duonglt.work@gmail.com

---

# Privacy policy

*Last updated: December 22, 2026.*

TradeLens is a desktop application. **There is no TradeLens server**: the app does not send your data to us.
Data leaves your computer only when you turn on one of the services below: sync (Google Drive, OneDrive) or the AI
assistant (OpenAI, Google Gemini).

## Data the app keeps

- Your journal, trades, playbooks, images and settings are stored in the app's data folder on your computer.
- Sign-in tokens (Google, Microsoft, Notion, ChatGPT) and the assistant's API keys are kept in the operating system's credential store (Windows
  Credential Manager, macOS Keychain), never in the data files.

## Google user data

When you choose "Sign in with Google", the app requests the following scopes and uses them only as described:

| Scope | Used for |
|---|---|
| `openid`, `email`, `profile` | Showing which account is signed in (name, email) on the sign-in and sync screen. |
| `drive.appdata` | Reading and writing your journal's sync files in **TradeLens's own hidden app folder** on your Google Drive. The app cannot see, read or change any other file on your Drive. |

- Data travels directly between your computer and Google; it passes through no other server.
- The app does not share, sell or transfer Google user data to anyone, does not use it for advertising, and does
  not use it to train AI models.
- TradeLens's use and transfer of information received from Google APIs adheres to the
  [Google API Services User Data Policy](https://developers.google.com/terms/api-services-user-data-policy),
  including the Limited Use requirements.

OneDrive (Microsoft account) is used the same way: only the app's own folder (`approot`).

## Notion

If you import from Notion, the app uses the integration token you created to read the databases you shared with
it, and stores the result on your computer.

## AI assistant

The AI assistant is **off by default**. When you turn it on in Settings and choose a service, the app sends data
straight from your computer to that service (OpenAI for "ChatGPT plan" and "OpenAI API", Google for "Gemini API"),
and only when you send a message or ask for a summary or a comment on a trade:

| Sent | When |
|---|---|
| The messages and images you send in the conversation | Always. Images are sent as they are, including any account name visible on them. |
| The trades your question is about: symbol, side, prices, SL/TP, times, R, setup and its grade, tags, mistakes, emotions before and after, market conditions, exit reason, stars, whether the plan was followed, whether there is a note | Always. |
| The missed trades your question is about: symbol, side, prices, SL/TP, when it was seen, the later price, the R it would have made, setup, why it was not taken, whether there is a note | Always. |
| Statistics in R and percentages, discipline scores, how many trades were missed and the R they would have made; the names of the options and setups in your journal | Always. |
| The server name and the last 3 digits of the login, to tell accounts apart | Always. |
| A trade's chart images (two at most) | When you ask for a comment on that trade. |
| Notes on trades and missed trades, why trades were entered, the day journal, the description and rules of setups | Only with "Let the AI read your notes" on. |
| Profit and loss in money, and volumes | Only with "Let the AI see money" on. |

- The app does not send your MT5 account name or full login, passwords, or tokens of other services.
- Each question goes with what was said before it in the conversation. When you stop sharing something or choose another
  service, what was said before is no longer sent.
- The conversation lives in the app's memory only, and is gone when you close the app or start a new conversation. A picture
  you paste (Ctrl+V) is written to the operating system's temporary folder; the app removes those older than a day the next
  time you paste one.
- The service handles what it receives under its own terms:
  [OpenAI](https://openai.com/policies/privacy-policy/), [Gemini API](https://ai.google.dev/gemini-api/terms).
  On Gemini's free tier, Google may use the content to improve its products and people may review it.
- Google user data received from Google Drive is not passed to the assistant as such: the assistant only reads the
  journal on your computer, when you ask it to.

## Deleting data and revoking access

- Choose "Sign out" in the app: the tokens are removed from your computer (for Google and ChatGPT, they are also
  revoked).
- Choose "Remove key" in Settings → AI assistant: the API key is removed from your computer.
- Revoke access at any time at [myaccount.google.com/permissions](https://myaccount.google.com/permissions).
- Delete the synced copy on Drive: Google Drive → Settings → Manage apps → TradeLens → "Delete hidden app data".
- Delete local data: uninstall the app and remove its data folder.

## Contact

duonglt.work@gmail.com
