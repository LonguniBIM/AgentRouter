# AI Quota Weekly 4.1 — Kế hoạch triển khai và nghiệm thu

Đọc cùng [đặc tả sản phẩm](SPEC-AI-Quota-4.1.md). Đích bàn giao là ứng dụng Windows chạy được với cả hai dịch vụ, có thể nâng cấp từ bộ cũ và quay lại khi cần. Đây là kế hoạch công việc, chưa phải báo cáo kiểm thử.

## 1. Chọn đường triển khai

**Đề xuất cho máy hiện tại** · Giữ bộ đọc, đăng nhập, quản lý và reset đang có. Tách phần giao diện khỏi xử lý dữ liệu theo từng bước, dùng bản 4.1 làm mốc so sánh. Không sao chép hồ sơ cá nhân sang thư mục dự án. Không cần viết lại cách đăng nhập để làm mới giao diện.

**Nếu dựng trên máy khác** · Trước khi cam kết thời gian, xác nhận có bộ codex-accounts gốc, các script phụ thuộc, CLI tương thích và quyền truy cập dữ liệu quota của từng dịch vụ. Chạy thử bằng hồ sơ thử nghiệm. Nếu thiếu nguồn dữ liệu hoặc chức năng reset, ghi rõ phần chưa hỗ trợ, dùng dữ liệu giả để tiếp tục phát triển giao diện và không nghiệm thu tích hợp đó cho đến khi xác minh được.

**Ước lượng để lập lịch** · Một lập trình viên Windows, tái sử dụng được các bộ đọc và có môi trường thử. Khoảng 8–12 ngày công, chưa tính thời gian chờ người dùng xác minh Google, thay đổi giao thức dịch vụ hoặc xây lại bộ đọc. Đây là ước lượng cho việc dựng và kiểm thử lại, không phải thời gian cài bản có sẵn.

## 2. Các mốc thực hiện

| Mốc | Ngày công | Công việc theo thứ tự | Đầu ra và điều kiện chuyển bước |
|---|---:|---|---|
| M0 · Chốt chuẩn | 0,5 | Kiểm kê phụ thuộc, xác định cách tìm script và thư mục cấu hình, ghi lại hành vi 4.1. Chuẩn bị tài khoản giả. | Có danh sách tệp cần phân phối, hai ảnh chuẩn, bộ mẫu không chứa thông tin thật. |
| M1 · Dữ liệu | 1–1,5 | Tạo mô hình dòng quota, thẻ tổng hợp, trạng thái từng dịch vụ, kho tùy chọn. Viết kiểm thử trước cho null, 0, nhóm và bộ lọc. | T01–T05 chạy không cần CLI. Một dòng lỗi không làm mất các tài khoản còn lại. |
| M2 · Bảng điều khiển | 1,5–2 | Dựng khung, lưới, thẻ, tab, menu, tìm, lọc, ghim và gợi ý bằng mẫu. Kiểm tra co giãn và bàn phím. | T06–T10, T19 đạt. Có ảnh hai tab ở ba độ rộng. |
| M3 · Tích hợp chỉ đọc | 1,5–2 | Nối từng bộ đọc, đọc danh tính app chính, gom nhóm, xử lý lỗi từng phiên, hủy và thời gian chờ. Thêm lịch làm mới. | T11–T14 đạt. Có thể phát bản xem thử chỉ đọc. |
| M4 · Quản lý phiên | 1,5–2,5 | Nối thêm, gỡ, khôi phục rồi đăng nhập lại. Kiểm tra danh tính trước khi thay phiên. Bảo toàn biệt danh và hồ sơ cũ. | T15–T18, T22 đạt trong môi trường thử. Không thay phiên mặc định. |
| M5 · Reset Codex | 0,5–1 | Nối điều kiện bật nút, hộp xác nhận, mã yêu cầu, kiểm tra yêu cầu đang chờ và đọc lại. | T20–T21 đạt bằng dịch vụ giả. Không tiêu lượt thật trong kiểm thử tự động. |
| M6 · Phát hành | 1,5–2,5 | Chạy hồi quy, kiểm tra quyền truy cập và phụ thuộc, đóng gói, thử nâng cấp và quay lại. | T23–T25 đạt. Có gói chạy, hướng dẫn, kết quả kiểm thử và danh sách giới hạn. |

M2 và M3 cùng phụ thuộc M1, có thể thực hiện song song nếu có hai người. Chỉ nối thao tác ghi sau khi danh tính và đọc quota ổn định. Nếu cần rút ngắn lịch, bàn giao M3 dưới nhãn bản chỉ đọc, không coi đó là bản tương đương 4.1.

## 3. Phân chia mã nguồn đề xuất

| Khối | Trách nhiệm | Kiểm thử độc lập |
|---|---|---|
| Domain | QuotaRow, AccountCardModel, ProviderState, quy tắc nhóm, điểm, màu, lọc, reset | Đầu vào JSON và đồng hồ giả, không khởi tạo giao diện |
| Providers | CodexProvider, AntigravityProvider, ánh xạ kết quả, nhận diện phiên mặc định | CLI giả trả JSON, lỗi hoặc chậm theo kịch bản |
| Infrastructure | Chạy PowerShell ẩn, đọc đồng thời stdout/stderr, timeout, hủy, xác thực đường dẫn, kho trạng thái | Thư mục tạm riêng và tiến trình con giả |
| Application | RefreshCoordinator, AccountService, ResetService, khóa thao tác và xử lý kết quả cũ | Cố tình trả kết quả sai thứ tự, hủy giữa chừng |
| WinForms | Dashboard, AccountCard, AccountManager, menu, thông báo, phím tắt | Vẽ ra bitmap từ dữ liệu giả, kiểm tra tọa độ, trạng thái nút |
| Packaging | Tìm bộ công cụ, kiểm tra trước khi chạy, bản dựng và tài liệu | Chạy từ đường dẫn có khoảng trắng, tiếng Việt, thiếu script |

Đây là ranh giới trách nhiệm đề xuất. Có thể giữ mã nguyên khối khi cần vá nhanh. Không đổi đồng thời giao thức JSON, định danh tài khoản và định dạng lưu trạng thái trong cùng một lần nâng cấp.

## 4. Bộ dữ liệu và cách chạy thử

- Tạo bộ mẫu 14 thẻ Codex, có acc1, acc2, acc10, hai workspace dùng chung email, một Desktop, một phiên lỗi không có email, một thẻ ẩn, một thẻ đang chờ reset. Thử riêng tập rỗng và tập chỉ có một thẻ.
- Tạo ít nhất 8 email Antigravity, mỗi email có 1–2 nhóm. Thêm một hồ sơ trùng và một hồ sơ ưu tiên sau đăng nhập lại. Một nhóm thiếu 5 giờ nhưng tuần bằng 0.
- Dùng giá trị 0, 1, 15, 15.1, 40, 40.1, 70, 99.9, 100, null, {}, chuỗi sai và trường vắng. Cố định đồng hồ, có thời điểm đã qua, sắp tới và lệch múi giờ.
- Chạy kiểm thử ghi với thư mục dữ liệu riêng và CLI giả. Không trỏ ca gỡ, đăng nhập lại hay reset tự động vào thư mục tài khoản thật. Phân biệt kiểm thử giao diện trong bộ nhớ với nhấp chuột thực tế.
- Có thể tái sử dụng work/manager/UiTests.cs, work/manager/tests.ps1, work/v4/Inspect.cs và work/v4/MenuCheck.cs sau khi kiểm tra đường dẫn đầu ra. Inspect.cs ghi ảnh mẫu, nên chuyển sang thư mục kiểm thử trước khi chạy lại. LaunchTests.cs đọc danh mục cài đặt hiện tại, tách khỏi bộ chạy cô lập.

## 5. Ma trận nghiệm thu

| ID | Thao tác | Kết quả bắt buộc |
|---|---|---|
| T01 | Đọc 15 nhóm, 8 email, một trường 5 giờ là {} và tuần bằng 0 | Còn 8 thẻ. Trường lỗi là N/A và tuần là 0%. |
| T02 | Hai hồ sơ Antigravity trùng email và có hồ sơ ưu tiên | Đúng một thẻ, đúng nhóm của hồ sơ ưu tiên, không nhân đôi quota. |
| T03 | Thử các biên 15, 15.1, 40, 40.1 | Lần lượt đỏ, vàng, vàng, xanh. Tuần thiếu cho nền trung tính. |
| T04 | A có 90/60, B có 80/100, C có 100/N/A | Chọn B. Lọc chỉ A thì chọn A. Dữ liệu cũ không được gợi ý. |
| T05 | Thẻ có một hạn mức 0 và một hạn mức thiếu | Khớp cả lọc sắp hết và lỗi, vẫn chỉ là một thẻ khi xem tất cả. |
| T06 | Thay chiều rộng 650, 958, 1250 ở 100% với đủ thẻ | 2, 3, 4 cột, không đè nút, không cuộn ngang thừa. Kiểm tra thêm tỷ lệ Windows 125% và 150%. |
| T07 | Tìm tên khác hoa thường, tìm email, Esc, đổi tab, Ctrl+F, F5 | Chọn đúng kết quả, xóa lọc đúng lúc, F5 chỉ đọc. |
| T08 | Ghim hai thẻ, đổi sắp xếp, mở lại | Ghim lên trước, nhớ tùy chọn, không giữ tìm kiếm cũ. |
| T09 | Sắp theo tuần tăng và thời gian làm mới | 0 đứng trước giá trị dương, thiếu dữ liệu xếp cuối. Bỏ qua mốc đã qua. |
| T10 | Cuộn xuống, tự làm mới cùng tập thẻ, đổi kích thước | Giữ vị trí sau cập nhật, thẻ cuối vẫn truy cập được. |
| T11 | Cùng email Codex khác workspace, thiếu workspace, rồi khớp đủ | Chỉ khớp đủ mới có viền chính. Khi chỉ biết email, dùng EMAIL APP. |
| T12 | Phiên mặc định Antigravity trùng hồ sơ phụ | Một thẻ chính duy nhất, các nhóm nằm trong cùng thẻ. |
| T13 | Codex thành công, Antigravity treo hoặc trả JSON hỏng và ngược lại | Dịch vụ tốt vẫn hoạt động. Dịch vụ lỗi giữ dữ liệu cũ có cảnh báo, không cập nhật nhầm thời gian. |
| T14 | Bấm làm mới liên tiếp, cho timer chạy khi đang quản lý, đóng lúc đọc | Không đọc chồng cùng nguồn, không kẹt nút hoặc tác động ứng dụng khác. |
| T15 | Đăng nhập mới, trùng email đang hiện, trùng email đã ẩn | Thêm đúng một thẻ hoặc chỉ đến thẻ có sẵn hay đường khôi phục. |
| T16 | Đăng nhập lại sai email, sai workspace, hủy hoặc hết giờ | Không thay phiên cũ, không đổi app chính. Có thông báo và thử lại được. |
| T17 | Đăng nhập lại thành công cả hai nguồn, kể cả hồ sơ lỗi | Giữ tên và cấu hình, đọc lại đúng người. Antigravity dùng hồ sơ mới không trùng thẻ. |
| T18 | Gỡ, khởi động lại, tìm trong Quản lý, khôi phục | Ẩn bền vững, tệp đăng nhập vẫn nguyên, khôi phục đúng thẻ. |
| T19 | Lặp 120 chu kỳ chuẩn bị, chọn và đóng menu, đổi thẻ, Esc, bấm ngoài, đóng cửa sổ | Không ObjectDisposedException, không chạy lặp lệnh, không tác động thẻ trước. Kiểm tra riêng vòng đời mô phỏng và thao tác thật. |
| T20 | Codex còn 76%, có 1 lượt, bấm Không rồi thử xác nhận trên dịch vụ giả | Nút bật. Hủy gửi 0 yêu cầu. Xác nhận gửi 1 yêu cầu. Desktop, Antigravity, dữ liệu cũ không được reset. |
| T21 | Dịch vụ giả nhận reset rồi mất phản hồi | Hiện chờ xác minh. Thử lại dùng đúng mã cũ, không trừ thêm lượt. |
| T22 | Thử khóa lạ, đường dẫn ngoài kho, tệp bị khóa, tên có dấu | Từ chối dữ liệu không hợp lệ, không làm mất cấu hình hay sai tiếng Việt. |
| T23 | Chạy từ Desktop, đổi thư mục cài, thiếu CLI hoặc script | Tìm đúng phụ thuộc hoặc nêu thành phần thiếu. Không báo nhầm là tài khoản đã bị xóa. |
| T24 | Nâng cấp trên dữ liệu thử rồi mở lại bản trước | Bảo toàn biệt danh, khóa ẩn, ghim và hồ sơ. Ghi rõ bản quá cũ có thể không hiểu danh sách ẩn. |
| T25 | Kiểm tra gói, nhật ký và lỗi giả lập | Không có token, cookie, URL chứa mã, hồ sơ thật, bản sao phiên hay dữ liệu cá nhân trong tệp phát hành. |

## 6. Mục tiêu hiệu năng đề xuất

Đo trên máy đích và ghi cấu hình, không coi các con số này là kết quả đã đạt của Weekly 4.1.

- Với 30 thẻ giả, đo 30 lần tìm và đổi lọc. Mục tiêu 95% lần thao tác vẽ xong trong 200 ms, không gọi CLI khi gõ.
- Chạy 30 vòng làm mới giả, kiểm tra số tiến trình con, bộ nhớ và đối tượng đồ họa sau mỗi 5 vòng. Không để số tiến trình hoặc tài nguyên menu tăng liên tục.
- Giả lập một bên trả sau 1 giây, bên kia sau 20 giây. Người dùng phải xem được bên nhanh trước khi bên chậm hoàn tất.
- Tách thời gian chờ CLI khỏi thời gian vẽ. Khi vượt giới hạn, hủy tiến trình do công cụ mở, hiện cảnh báo, cho thử lại và giữ dữ liệu cũ.

## 7. Đóng gói, phát hành và quay lại

1. Biên dịch bản Release có phiên bản riêng. Giữ bản cũ nguyên vẹn. Với mã tham chiếu dùng trình biên dịch .NET Framework, đích winexe và thư viện System.Windows.Forms, System.Drawing, System.Core, System.Web.Extensions.
2. Đưa EXE và các script cần thiết vào thư mục phiên bản. Trỏ cấu hình đến bộ codex-accounts hợp lệ trên máy đích. Tạo shortcut trên Desktop. EXE 4.1 hiện tại còn tìm script ở đường dẫn lúc dựng, nên chép riêng EXE sang máy khác chưa đủ.
3. Trước khi chuyển phiên bản, sao lưu cục bộ tệp tùy chọn, biệt danh và danh mục với quyền truy cập phù hợp. Không đóng gói kho đăng nhập hoặc bản sao phiên vào bộ cài.
4. Chạy bộ giả lập trước. Sau đó đối chiếu chỉ đọc với từng dịch vụ, kiểm tra một thẻ chính và một thẻ phụ. Đăng nhập tương tác do người dùng thực hiện. Ghi ca chưa thử là chưa xác minh.
5. Nếu lỗi danh tính, mất thẻ, ghi sai phiên, reset trùng hoặc ứng dụng văng, dừng phát hành. Đóng bản mới, mở bản trước, chỉ khôi phục tệp cấu hình đã sao lưu nếu cần. Không tự ghi đè phiên đăng nhập.
6. Bàn giao mã nguồn, lệnh dựng, gói chạy, ảnh mẫu, hướng dẫn, ma trận T01–T25 có kết quả và giới hạn. Chưa đánh dấu hoàn tất nếu còn lỗi làm mất dữ liệu, thao tác sai tài khoản hoặc dùng lượt ngoài ý muốn.

