# typeit

Ứng dụng viết văn bản thuần bằng Rust + AppKit, dành cho macOS. Có Light/Dark,
font Helvetica Neue 16 pt, cột chữ rộng tối đa khoảng 700 pt và bộ đếm từ ở góc
trên bên phải, cùng thanh tiêu đề tài liệu. Không phân tích hay hiển thị Markdown.

## Chạy

Mở `output/typeit.app`. Có thể kéo app vào Applications để dùng thường xuyên.
Bản dựng hiện tại dành cho Apple Silicon, được ký ad hoc để chạy trên máy cục bộ.

## Thanh tiêu đề

Tên tài liệu nằm ở thanh trên, cạnh biểu tượng file. Bấm tên hoặc mũi tên
để mở bảng native macOS với Name, Tags và Where: đổi tên, gắn Finder tags hoặc
chuyển nơi lưu. Tài liệu chưa lưu sẽ dùng tên Untitled. Bộ đếm Word/Words nằm
bên phải trên cùng, không chiếm diện tích phía dưới trang viết. Thanh tiêu đề
cùng màu với nền trang và giữ các nút đóng/thu nhỏ/toàn màn hình của macOS.
Nút **☰ Menu** bên phải mở nhanh New, Open, Open Folder, Save, Save As và các
chế độ View. Nút **Toggle Sidebar** cạnh đó bật/tắt danh sách file bên trái.

Chuột phải lên tên file mở **Show in Finder**, **Copy Relative Path** và
**Copy Path**. Show in Finder mở thư mục chứa file và chọn file đó. Copy Path
lấy đường dẫn đầy đủ, giữ nguyên dấu cách và tiếng Việt, không mã hóa thành URL.
Đường dẫn tương đối tính từ thư mục đang duyệt trong sidebar, kể cả khi sidebar
đang đóng; file ở ngoài thư mục dùng `../`. Nếu chưa chọn thư mục, dùng thư mục
chứa file làm gốc. Menu dùng đường dẫn hiện tại sau Save As/đổi tên/chuyển nơi
lưu. Tài liệu Untitled chưa lưu chưa có đường dẫn để sao chép.

## Phím tắt

Cmd+F mở thanh tìm kiếm nội dung ngay trong bài; Cmd+G / Shift+Cmd+G chuyển
đến kết quả tiếp theo / trước đó. Esc khi ở ô Find (hoặc nút Done) đóng thanh tìm kiếm.

Cmd+T mở **Go to File**: gõ tên hoặc chữ viết tắt để lọc trực tiếp, dùng ↑/↓
và Enter để mở (hoặc double-click), Esc để đóng. Tìm đệ quy trong folder sidebar,
kể cả khi sidebar đang ẩn, chỉ lấy `.txt` và `.md` (không phân biệt hoa/thường).
Nếu chưa có folder thì dùng thư mục chứa file hiện tại hoặc cho chọn folder.
Hiện tối đa 100 kết quả, kèm đường dẫn tương đối để phân biệt tên trùng nhau.
Quét nền để cửa sổ vẫn phản hồi; bỏ qua tệp/thư mục ẩn và symlink, báo số mục
không đọc được. Danh sách được quét mới mỗi lần Cmd+T. Mở file vẫn đi qua hộp
hỏi lưu thay đổi hiện tại.

| Phím | Thao tác |
| --- | --- |
| ⌘N | Trang mới |
| ⌘O | Mở văn bản UTF-8 |
| ⌘S | Lưu |
| ⇧⌘S | Lưu thành tệp khác |
| ⌘Z / ⇧⌘Z | Hoàn tác / làm lại |
| ⇧⌘F | Toàn màn hình |
| ⇧⌘L | Chuyển Light/Dark |
| ⇧⌘B | Bật/tắt sidebar |
| ⇧⌘O | Chọn thư mục cho sidebar |

Menu File và Edit chứa các thao tác tương ứng. Dán văn bản luôn bỏ định dạng.
Mở tệp qua ⌘O; phiên bản này chưa đăng ký thành ứng dụng mặc định cho `.txt`.

## Giao diện

Chọn **View → Dark Mode** hoặc **⇧⌘L** để chuyển sáng/tối ngay, kể cả khi đang
viết hoặc bôi đen. Dấu tích cho biết Dark Mode đang bật. App nhớ lựa chọn
cho lần mở sau, độc lập với giao diện hệ thống; lần đầu mặc định Light.

Cả hai theme dùng Helvetica Neue 16 pt, chiều cao dòng 26 pt theo phần văn bản
thường của Typora Night trên macOS, với khoảng cách thêm 24 pt giữa các đoạn.
Một Enter tạo đoạn mới; dòng tự cuốn trong cùng đoạn vẫn cách 26 pt. Nếu file
đã có một dòng trống giữa hai đoạn, dòng đó cung cấp khoảng cách 24 pt thay
vì cộng thêm lần nữa. Các dòng trống bổ sung vẫn tạo thêm khoảng trống.
Đây chỉ là cách hiển thị: app giữ nguyên mọi ký tự và xuống dòng khi lưu.
Dark dùng nền `#363B40`, chữ `#B8BFC6`;
Light dùng nền trắng, chữ `#333333`. Thanh tiêu đề, con trỏ, bộ đếm và trạng
thái lưu đổi màu cùng trang. Đổi theme chỉ đổi cách hiển thị, không sửa nội
dung tệp hoặc đánh dấu tài liệu đã chỉnh sửa. Chưa có bộ chọn font/cỡ chữ riêng.

## Sidebar

Sidebar có nền riêng theo Light/Dark; đóng lại để vùng viết dùng toàn bộ cửa
sổ. Dùng **Choose Folder…** hoặc **File → Open Folder…** để chọn thư mục.
Nhấp đúp thư mục để đi vào, nút mũi tên lên để trở về thư mục cha. Nhấp đúp
file (hoặc chọn bằng phím mũi tên rồi Return) để mở trong editor. Khi đang
có thay đổi chưa lưu, app hỏi Save / Cancel / Don’t Save trước khi chuyển;
Cancel giữ nguyên tài liệu. Chọn thư mục chỉ thay đổi danh sách duyệt file.

Danh sách hiển thị thư mục, tệp `.txt`, `.text`, `.md`, `.markdown` và tệp không
có phần mở rộng; bỏ qua mục ẩn. File Markdown vẫn được đọc dưới dạng text
thuần. App nhớ thư mục và trạng thái mở/đóng sidebar cho lần chạy sau.
Mở file hoặc Save As sẽ chuyển sang thư mục chứa file đó. Danh sách đang
hiện được kiểm tra khoảng mỗi 2 giây để cập nhật file mới/xóa/đổi tên. Bản
này duyệt từng thư mục, chưa có cây thư mục mở nhiều nhánh, tìm kiếm hoặc Outline.

## Đếm từ và lưu bản đang viết

Mỗi cụm phân cách bằng khoảng trắng, có ít nhất một chữ hoặc số, được tính là
một từ. `don't` và `well-being` mỗi cụm là một từ; dấu câu đứng riêng không tính.
Với tiếng Việt, đây là đếm theo khoảng trắng (ví dụ “Việt Nam” = 2), không phải
tách từ theo ngữ nghĩa. Ký hiệu Markdown không tạo định dạng.

Khi bôi đen văn bản, bộ đếm trên thanh tiêu đề tự chuyển sang số từ trong vùng
được chọn. Bỏ chọn để trở lại số từ của toàn bộ tài liệu. Chọn riêng dấu câu
hoặc emoji sẽ hiện 0 Words; bôi đen không làm tài liệu bị đánh dấu đã sửa.

Văn bản giữ trong máy. Các tài liệu đã có nơi lưu dùng autosave native macOS;
⌘S vẫn lưu ngay. Đổi tên hoặc chuyển thư mục trên thanh tiêu đề cập nhật đích
lưu hiện tại, không tạo thêm một bản ở tên cũ. Bản này không bật lịch sử phiên bản.

Cạnh bộ đếm từ, `Saved at HH:mm:ss` xác nhận lần lưu thành công theo giờ máy.
⌘S trên tệp không có thay đổi cũng xác nhận lại giờ ngay. Gõ tiếp sẽ hiện
`Unsaved changes`; autosave thành công cập nhật trạng thái trong khoảng 2 giây.
Trang mới hiện `Not saved`; tệp vừa mở/nạp lại hiện `Loaded from disk`.
Hủy hoặc lỗi lưu không tạo mốc giờ lưu mới.

App tự nhớ file đang viết. Khi mở lại, thanh tiêu đề và ⌘S tiếp tục dùng đúng
file đó. Nếu file đã đổi khi app đóng và không còn bản nháp chưa lưu, app nạp
nội dung mới trên đĩa. Nếu cả bản nháp và file đều đổi, hộp thoại chọn phiên
bản xuất hiện như khi sửa bằng app khác. File bị xóa/không đọc được sẽ được
báo; nội dung khôi phục vẫn ở editor, dùng Save As để lưu riêng.

Trạng thái khôi phục nằm tại
`~/Library/Application Support/Plain/session.plist`: đường dẫn file, bản đang
viết và bản gốc để so sánh xung đột được ghi cùng nhau bằng thay thế nguyên tử.
Sau mỗi lần sửa, mở/lưu file và khi thoát, app cập nhật trạng thái; kiểm tra
định kỳ cũng ghi nhận đổi tên/chuyển vị trí từ thanh tiêu đề. Không ghi lại
nếu trạng thái không đổi. Chỉ giữ một tài liệu gần nhất. Trang mới chưa có
file vẫn mở lại thành Untitled; chọn Don’t Save sẽ bỏ các thay đổi đó, không
khôi phục chúng vào lần sau. Cancel giữ nguyên phiên đang viết.

Lần nâng cấp đầu, app đọc `draft.txt` cũ nếu chưa có `session.plist`, giữ bản
khôi phục cũ nguyên vẹn. Vì bản cũ không lưu đường dẫn, cần mở/lưu file một
lần để thiết lập liên kết; từ đó app tự nhớ. Các tệp này chỉ nằm trên máy.

Việc lưu tài liệu dùng safe-save của AppKit, bao gồm giữ metadata của file.
Bản khôi phục được ghi bằng tệp tạm cùng thư mục rồi đổi tên. Tệp UTF-8 mở sai
định dạng hoặc lỗi lưu sẽ được báo; app giữ văn bản trong editor.

## Đồng bộ khi file được sửa ở ứng dụng khác

Khi cửa sổ hoặc ứng dụng active trở lại, typeit kiểm tra ngay sau khi macOS
hoàn tất chuyển focus. Một timer kiểm tra khoảng mỗi 2 giây, kể cả khi file
được thay thế bằng thao tác lưu tệp tạm rồi rename. App so sánh nội dung đầy đủ,
không chỉ dựa vào ngày sửa file. Khi đang mở hộp thoại, kiểm tra chờ hộp thoại đóng.

Nếu chỉ bản trên đĩa thay đổi, typeit tự nạp lại, cập nhật số từ và giữ vị trí
con trỏ/khung nhìn trong phạm vi văn bản mới. Nếu cả bản nháp và file đều thay
đổi, hộp thoại hiển thị hai bản cạnh nhau và cho chọn:

- **Keep typeit Draft**: giữ nội dung đang viết trong typeit; dùng bản này cho
  lần lưu tiếp theo. Nếu đang bấm Save, app lưu bản đã chọn ngay.
- **Use Disk Version**: nạp bản do ứng dụng khác lưu.
- **Decide Later**: giữ nguyên hai bản, chặn lưu đè/autosave khi chưa giải quyết.
  Cùng một thay đổi trên đĩa không hỏi lại theo timer; khi quay lại cửa sổ,
  bấm Save hoặc có thay đổi mới, app cho chọn lại.

Trước khi áp dụng một lựa chọn, hai bản được lưu vào
`~/Library/Application Support/Plain/conflicts/<mốc-thời-gian>/` với tên
`typeit-draft.txt`, `disk-version.txt` và `source-path.txt` để biết file gốc.
Nếu không thể sao lưu hoặc file lại đổi trong lúc hộp thoại đang mở, app chưa
áp dụng lựa chọn và kiểm tra lại. Chưa có tính năng ghép hai bản tự động.

Cả Save và autosave kiểm tra lại nội dung trước khi ghi vào file hiện tại.
Nếu file bị xóa, không đọc được hoặc không còn là UTF-8, app giữ bản nháp và
không tự ghi đè/tạo lại file; dùng Save As để lưu một bản riêng. Nạp bản ngoài
sẽ xóa lịch sử Undo cũ để tránh hoàn tác nhầm sang một phiên bản khác.

## Phát triển

Cần Rust stable và Xcode Command Line Tools. Mã ứng dụng nằm ở `src/`;
`scripts/icon.swift` chỉ vẽ biểu tượng lúc đóng gói, không phải mã chạy của app.

```sh
make build
make install
open output/typeit.app
```

`make` tương đương `make build`. `make install` build và cài vào
`/Applications/typeit.app`; mở lại app để dùng bản mới. Có thể đổi đích bằng
`make install APP_DIR="$HOME/Applications"`. `make test` chạy các unit test.
Lệnh này cũng đo khoảng cách thực bằng TextKit trên main thread qua
`examples/check_spacing.rs`, gồm dòng tự cuốn, xuống dòng LF/CRLF/CR, Unicode
và bảo toàn vùng nhập đang ghép dấu (IME).

Script đặt đầu ra Cargo và tệp icon trung gian ở thư mục tạm ngoài BoxSync.
Chỉ gói app bàn giao nằm ở `output/`. Kiểm tra:

```sh
CARGO_TARGET_DIR=/private/tmp/plain-writer-build cargo test --locked
CARGO_TARGET_DIR=/private/tmp/plain-writer-build cargo clippy --locked -- -D warnings
```

Tham khảo API: [objc2 AppKit](https://docs.rs/objc2-app-kit/0.3.2/objc2_app_kit/)
và [text container margins của Apple](https://developer.apple.com/library/archive/documentation/Cocoa/Conceptual/TextUILayer/Tasks/SetTextMargins.html).
