# AI Quota Weekly 4.1 — Đặc tả sản phẩm và kỹ thuật

**Mục tiêu** · Dựng lại ứng dụng Windows để một người quản lý nhiều phiên Codex và Antigravity, nhận ra tài khoản đang dùng, chọn tài khoản còn quota và xử lý phiên lỗi từ cùng một bảng. Giao diện tiếng Việt. Mốc đối chiếu là Weekly 4.1.

**Phạm vi** · Đây là đặc tả để triển khai lại. Các ví dụ dữ liệu đều giả lập. Mục tiêu kiểm thử và yêu cầu đóng gói mới được ghi riêng trong [kế hoạch](PLAN-AI-Quota-4.1.md). Không cần truy cập tài khoản thật để dựng giao diện.

## 1. Kết quả người dùng cần đạt

| Mã | Tình huống | Kết quả quan sát được |
|---|---|---|
| F01 | Mở ứng dụng | Đọc hai dịch vụ độc lập, hiện dữ liệu bên nào xong trước. Không tự mở trình duyệt. |
| F02 | Có nhiều phiên | Hai tab có số thẻ, một thẻ Antigravity cho mỗi email. Không tạo thẻ cho thư mục trống chưa từng đăng nhập. |
| F03 | Muốn biết đang dùng nick nào | Viền xanh cyan và nhãn APP CHÍNH khi đủ bằng chứng. Không suy đoán từ thứ tự hoặc tên acc. |
| F04 | Muốn chọn nick cho việc nặng | Gợi ý theo dữ liệu mới, có đủ hai hạn mức và thuộc tập đang hiển thị. |
| F05 | Muốn tìm tài khoản | Tìm tức thời, lọc, sắp xếp, ghim, sao chép email và đổi tên. |
| F06 | Muốn thêm nick | Đăng nhập qua CLI và trình duyệt theo yêu cầu của người dùng. Không thay đổi phiên mặc định. |
| F07 | Phiên cũ lỗi hoặc N/A | Giữ thẻ để sửa. Đăng nhập lại có đối chiếu danh tính. Sai email hoặc workspace thì giữ nguyên phiên cũ. |
| F08 | Muốn dọn bảng | Gỡ có xác nhận, tìm lại trong Quản lý và khôi phục được. Không xóa thông tin đăng nhập. |
| F09 | Có lượt reset Codex | Cho phép yêu cầu khi đủ điều kiện, kể cả quota còn trên 0%. Không trừ lượt do bấm lặp. |
| F10 | Một dịch vụ mất kết nối | Giữ dữ liệu đã có, báo cũ hoặc thiếu, không làm trống dịch vụ còn lại. |

Ngoài phạm vi gồm tự chuyển tài khoản trong app chính, tự dùng lượt reset, tự vượt xác minh đăng nhập, đăng xuất toàn máy, xóa vĩnh viễn thông tin đăng nhập và đồng bộ tài khoản lên máy chủ riêng.

## 2. Màn hình và tương tác

Ảnh tham chiếu dùng dữ liệu mẫu. Bản 4.1 sửa vòng đời menu, giữ bố cục 4.

### Codex

![Bảng Codex](Weekly-4-Codex.png)

### Antigravity

![Bảng Antigravity](Weekly-4-Antigravity.png)

| Vùng | Nội dung và hành vi |
|---|---|
| Đầu trang | Logo AQ, số thẻ đang thấy, số sắp hết, số lỗi/N/A, chú giải màu. Bên phải là gợi ý kèm nhãn tài khoản, 5 giờ và tuần. |
| Hàng 1 | Tab Codex và Antigravity kèm số thẻ chưa gỡ trước lọc. Bên phải là nút thêm đúng dịch vụ, Quản lý, Làm mới. |
| Hàng 2 | Ô tìm co giãn, bộ lọc, sắp xếp, công tắc tự cập nhật, chu kỳ 1/5/10 phút. Mặc định 5 phút. |
| Lưới | Nền tối, thẻ bo góc, cuộn dọc. Mỗi hàng căn theo thẻ cao nhất. Giữ vị trí cuộn khi tự làm mới. |
| Chân trang | Thời điểm đọc thành công gần nhất của tab theo UTC+7, đếm ngược hoặc trạng thái tắt, cảnh báo nếu lỗi. |

Kích thước tham chiếu tính theo pixel ở mức 100%. Cửa sổ mặc định khoảng 958 × 824, giới hạn theo chiều cao khả dụng. Tối thiểu 650 × 520. Lề ngang 17, khe ngang 12, khe dọc 10. Lưới lấy phần nguyên của (chiều rộng vùng thẻ + 10) / 282, giới hạn 1–4 cột và số thẻ. Trừ chiều rộng thanh cuộn trước khi chia cột. Với đủ thẻ, các độ rộng 650, 958 và 1250 tương ứng 2, 3 và 4 cột.

### Cấu trúc thẻ

- Dòng đầu là biệt danh, nút ••• và nhãn accN, AG N hoặc Desktop. Dòng hai là email và gói. Ưu tiên biệt danh đã lưu, tên dịch vụ trả về, phần trước @, cuối cùng là nhãn. Tên dài rút gọn, tooltip hiển thị đủ.
- Bên trái là vòng tròn 5 giờ có phần trăm ở giữa. Bên phải là số phần trăm tuần lớn và thanh liền. Mỗi hạn mức có giờ làm mới dạng dd/MM HH:mm. Thiếu thời gian hiển thị dấu —.
- Codex cao khoảng 168 px. Antigravity cao khoảng 91 + 102 × số nhóm px. Mỗi nhóm có tiêu đề riêng và hai chỉ số. Không cộng phần trăm giữa các nhóm.
- Nền chuyển liên tục từ đỏ qua vàng tới xanh theo tuần còn lại. Ô trong cùng tông, không dùng nền đen đặc. Nền trung tính khi dữ liệu cũ hoặc thiếu tuần ở bất kỳ nhóm nào. Viền cyan cho tài khoản chính độc lập với màu nền.
- Màu chỉ số theo phần trăm còn lại của chính nó. Đỏ khi ≤15%, vàng khi >15% đến 40%, xanh khi >40%, xám khi N/A. Luôn có số hoặc chữ bên cạnh màu.
- Chân thẻ ghi trạng thái và nút reset riêng cho Codex. Trần chi tiêu và hạn mức thời gian là hai trạng thái khác nhau. Không đổi tuần thành 0 chỉ vì bị hạn chế.
- ••• hoặc chuột phải mở menu ghim, sao chép email nếu có, đăng nhập lại, gỡ, đổi tên và quản lý tất cả. F2 đổi tên, để trống để trả về mặc định. Giới hạn 60 ký tự.

### Tìm, lọc và sắp xếp

Thứ tự xử lý là chọn dịch vụ → loại thẻ ẩn → nhóm Antigravity → tìm và lọc → sắp xếp → đưa các thẻ ghim lên đầu, giữ thứ tự tương đối. Số trên tab tính trước tìm và lọc. Thống kê và gợi ý tính sau lọc.

| Lựa chọn | Quy tắc |
|---|---|
| Tìm | So khớp chuỗi con không phân biệt hoa thường trên tên, email, nhãn, workspace, gói. |
| Đã ghim / App chính | Theo định danh đã ghim / phiên mặc định xác minh gần nhất còn mới. |
| Lỗi / N/A | Có nhóm thiếu một hạn mức, lỗi đọc hoặc cần đăng nhập lại. |
| Còn ≤15% | Ít nhất một hạn mức đã biết ≤15%, gồm 0. Có thể cùng thuộc nhóm lỗi. |
| Còn lượt reset | Chỉ Codex, dữ liệu mới, hồ sơ quản lý có số lượt dương. |
| Đủ dùng | Trạng thái OK, dữ liệu mới và đủ, mọi hạn mức >15%. |
| Sắp xếp | Mặc định theo tài khoản, 5 giờ giảm, tuần giảm, tuần tăng, lần làm mới sắp tới, tên A–Z. N/A xếp cuối khi không có giá trị. Mốc sắp tới lấy thời điểm tương lai gần nhất trong mọi nhóm. |

Ctrl+F tìm, Esc bỏ tìm và lọc, Ctrl+Tab đổi dịch vụ, F5 đọc lại cả hai. Đổi tab xóa tìm và lọc. Lưu tab, ghim, thứ tự, công tắc và chu kỳ qua lần mở sau. Không có kết quả phải phân biệt được với chưa đăng nhập, đang tải và không đọc được dữ liệu.

## 3. Quy tắc danh tính và quota

**Codex** · Hồ sơ quản lý dùng khóa Codex:accN. Đọc tài khoản mặc định trong home của ứng dụng bằng account/read, tôn trọng kho đăng nhập hiện có. Đối chiếu email và workspace đã biết. Khớp đầy đủ mới ghi APP CHÍNH. Chỉ khớp email thì ghi EMAIL APP. Khi không tìm thấy hồ sơ khớp đầy đủ, có thể thêm Codex:Desktop cho phiên mặc định. Không reset trực tiếp thẻ Desktop. Không hợp nhất hai workspace vì trùng email.

**Antigravity** · Đọc trạng thái đăng nhập mặc định bằng agy login --status. Chuẩn hóa email bằng bỏ khoảng trắng hai đầu và chuyển chữ thường. Khóa Antigravity:agy-<SHA256 email đã chuẩn hóa>. Chỉ nhận hồ sơ phụ đã xác minh. Ưu tiên hồ sơ đăng nhập lại thành công, bỏ trùng theo khóa trước khi nhóm model. Tài khoản chính được đánh dấu theo email mặc định, không theo thư mục được chọn để đọc quota.

**Giới hạn nhận diện** · Đây là phiên mặc định tại lần đọc gần nhất. App dùng home tùy chỉnh, nhiều hồ sơ cùng danh tính hoặc workspace trùng tên có thể làm kết quả mơ hồ. Không theo dõi cửa sổ đang có tiêu điểm. Ẩn nhãn chính khi dữ liệu đã cũ.

**Chuẩn hóa** · Đầu vào là phần trăm còn lại từ 0 đến 100. Nếu nguồn trả phần trăm đã dùng, chỉ chuyển đổi một lần ở bộ đọc. Giá trị null, thiếu, đối tượng rỗng hoặc không hợp lệ trở thành N/A. Số 0 là hết thật. Không để một trường sai kiểu phá toàn bộ danh sách. Nếu cả phản hồi lỗi định dạng, giữ bản đọc trước và báo lỗi. Phần trăm hiển thị tối đa một chữ số thập phân.

**Gợi ý** · Mỗi thẻ lấy giá trị thấp nhất của từng cửa sổ qua các nhóm. Loại thẻ thiếu dữ liệu, cũ, 5 giờ <70% hoặc tuần <40%. Antigravity yêu cầu mọi nhóm OK. Codex nhận OK hoặc Spend cap reached khi OrdinaryUsageAllowed là true và RateLimitReachedType rỗng. Điểm = 0,75 × 5 giờ + 0,25 × tuần. Chọn điểm cao nhất, hòa thì giữ thứ tự hiển thị. Không có ứng viên thì hiện thông báo. Không tự chuyển phiên.

Ví dụ hai thẻ đủ điều kiện, A còn 90% và 60% đạt 82,5 điểm. B còn 80% và 100% đạt 85 điểm. Chọn B. Với Antigravity có nhóm thứ hai thiếu tuần, vẫn hiện số của nhóm thứ nhất nhưng không đề xuất thẻ.

## 4. Luồng có thay đổi trạng thái

1. **Thêm** · Tạo hồ sơ riêng, chạy đăng nhập tương tác chính thức khi người dùng bấm, đọc lại danh tính. Với Antigravity, nếu trùng thì chuyển tab, tìm thẻ có sẵn hoặc chỉ cách khôi phục thẻ ẩn. Nếu yêu cầu xác minh, hiện hướng dẫn và để người dùng tự hoàn tất. Phân biệt hủy, hết thời gian, cổng bận và lỗi kết nối khi nguồn có thông tin.
2. **Đăng nhập lại** · Chọn đúng AccountRef trong danh mục. Nếu Codex chưa biết email, hỏi email kỳ vọng. Đăng nhập vào thư mục tạm riêng. Xác minh email, workspace Codex nếu có, khóa Antigravity và phiên mặc định không đổi. Chỉ sau đó thay tệp phiên Codex theo cách nguyên tử có sao lưu hoặc ghi hồ sơ Antigravity ưu tiên. Giữ cấu hình và tên. Thẻ Desktop tạo hồ sơ phụ, không ghi vào phiên mặc định. Sai danh tính, hủy hay lỗi thì không thay phiên cũ. N/A do nguồn thiếu trường vẫn có thể còn.
3. **Gỡ và khôi phục** · Xác nhận rõ chỉ ẩn. Cập nhật danh sách Hidden bằng khóa đã biết. Quản lý hiển thị cả phiên lỗi và đã gỡ, tìm theo dịch vụ, nhãn, email, có tùy chọn chỉ hiện tài khoản đã gỡ. Khôi phục bỏ khóa ẩn rồi đọc lại.
4. **Reset** · Chỉ cho hồ sơ Codex được quản lý, dữ liệu mới, không bận và có lượt hoặc yêu cầu đang chờ xác minh. Mở xác nhận mặc định Không, ghi rõ nick và chi phí một lượt. Yêu cầu mới có mã duy nhất. Khi chưa rõ kết quả, xác minh với mã cũ, không gửi lượt mới. Xử lý thành công, đã dùng, hết lượt, chưa đủ điều kiện và chưa xác định. Đọc lại sau thao tác. Dịch vụ quyết định cửa sổ được reset. F5 không gọi reset.

## 5. Hợp đồng kỹ thuật

Bản tham chiếu dùng C# WinForms trên .NET Framework, Windows PowerShell và CLI cài trên máy. Phân tách lớp giao diện, quy tắc thuần, điều phối tiến trình, bộ đọc từng dịch vụ và kho trạng thái. Không nhúng cách đọc bí mật vào giao diện.

| Thành phần tham chiếu | Trách nhiệm |
|---|---|
| AI-Quota-Weekly-4.1.cs | Cửa sổ, lưới, vẽ thẻ, chuẩn hóa JSON, thao tác và điều phối làm mới |
| account-manager.ps1 | Action ReadCodex, ReadAntigravity, Catalog, Hide, Restore, Relogin. Nhận BundleRoot, AccountRef, ExpectedEmail theo thao tác |
| quota-manager-core.ps1, quota-manager-loginlib.ps1, codex-add.ps1 | Đọc tài khoản và quota Codex, đăng nhập cách ly |
| quota-manager-aglib.ps1, quota-v3.ps1 | Trạng thái, nhóm quota, thêm tài khoản Antigravity |
| Bộ codex-accounts gốc | Hồ sơ accounts/accN, cấu hình, codex-reset.ps1 và phụ thuộc reset |

**Giao tiếp** · stdout UTF-8 chỉ chứa JSON. Mảng đọc có một dòng cho mỗi tài khoản Codex hoặc mỗi nhóm Antigravity. Catalog trả bản ghi Ref, Provider, Account, Email, Status, WorkspaceName, IsHidden, IsPrimary, PrimaryLabel. Lệnh thay đổi trả Outcome như hidden, restored, relogged, wrongEmail, wrongWorkspace, notFound, signInFailed, failed. Ánh xạ lỗi ra tiếng Việt, không hiển thị stderr thô. AGY_INCOMPLETE báo đọc thiếu một phần.

Ví dụ một dòng dữ liệu giao diện sau chuẩn hóa

~~~json
{
  "Provider": "Codex", "AccountRef": "Codex:acc2", "Account": "acc2",
  "AccountEmail": "demo@example.com", "WorkspaceName": "Studio",
  "AccountDisplayName": "Studio", "Plan": "Team", "Status": "OK",
  "IsHidden": false, "IsPrimary": true, "PrimaryLabel": "APP CHÍNH",
  "FiveHourRemainingPercent": 76, "WeeklyRemainingPercent": 0,
  "FiveHourResetsAt": "2027-01-15T14:20:00+07:00",
  "WeeklyResetsAt": "2027-01-19T08:00:00+07:00",
  "OrdinaryUsageAllowed": true, "RateLimitReachedType": null,
  "ResetAvailableCount": 1, "ResetPending": false
}
~~~

Với Antigravity, thêm AccountKey và Group. Các dòng cùng AccountKey tạo QuotaGroups ở giao diện. Trường riêng của Codex không áp dụng thì để null. Khi đọc lỗi, dùng email đã biết để người dùng nhận ra hồ sơ, không dùng email lưu cũ làm bằng chứng đăng nhập mới.

**Điều phối** · Đọc hai dịch vụ bất đồng bộ, không chặn luồng giao diện. Mỗi dịch vụ có mốc thành công và trạng thái riêng. Không chạy hai lần đọc cùng dịch vụ chồng nhau. Tạm dừng lịch khi xác nhận, quản lý hoặc đăng nhập. Lỗi đọc phải mở lại các nút. Không chặn reset Codex chỉ vì Antigravity còn tải. Khi đóng chỉ dừng tiến trình con do công cụ tạo. Giữ hai ContextMenuStrip theo vòng đời cửa sổ, dọn mục cũ trước lần mở sau, không Dispose ngay trong Closed.

**Lưu trữ cục bộ** · Trong %LOCALAPPDATA%\AI-Quota, weekly4.json giữ tùy chọn, account-manager.json giữ Hidden, Known và Preferred, thư mục Antigravity giữ các hồ sơ riêng. quota-ui-settings.json nằm ở bộ Codex gốc và giữ biệt danh. Đọc ghi UTF-8, khóa khi cập nhật chung, ghi tạm rồi thay nguyên tử. Chỉ nhận nhãn hợp lệ trong thư mục đã định, từ chối đường dẫn chuyển hướng. Cấu hình home cho tiến trình con, không đổi biến toàn máy. Không đưa token, URL đăng nhập chứa mã, cookie hoặc tệp phiên vào log, ảnh mẫu hay gói phát hành. Bản sao phiên và hồ sơ tạm có thể còn trên máy, phải giới hạn quyền truy cập.

## 6. Điều kiện bàn giao

Thực hiện các ca nghiệm thu trong [PLAN](PLAN-AI-Quota-4.1.md), kèm ảnh minh họa hai dịch vụ, hướng dẫn chạy, danh sách phụ thuộc và cách quay lại phiên bản trước. Ghi rõ phần nào kiểm tra bằng dữ liệu giả và phần nào đã xác nhận bằng dịch vụ thật.

