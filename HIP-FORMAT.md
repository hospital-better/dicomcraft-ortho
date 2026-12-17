# HIP v2

HIP file format © Seon-Jin Yoon (윤선진) · seonjinyoon.com

공개 형식입니다. 누구나 독립적으로 호환 소프트웨어를 구현하고 HIP 파일을 생성, 열람, 수정 및 업데이트할 수 있습니다. 프로그램 소스, 개인 정보와 영상의 권리는 별도입니다.

Anyone may independently implement this open format and create, read or update HIP files. These permissions exclude the viewer source and the data in individual files.

## Container

ZIP32 with ASCII paths, CRC32, up to 2048 entries, 256 MiB maximum for both archive and total expanded data. This reader expects version made by and needed 20, flags 0, time 0, DOS date 33, method 0 or raw DEFLATE 8, attributes 0, single disk, local and central records in the same order, no extra fields, descriptors or comments. Store sizes in both records. Never use source names as extraction paths.

## manifest.json

UTF-8 JSON up to 8 MiB. Use version 2, series (original SeriesInstanceUID string or empty), format_rights (the bilingual attribution and permission above), instances, view, cards and annotations.

- Each instances item has source (base filename) and frames (positive count). Entry dicom/000000.dcm is the first unchanged source file. Increment zero-based six-digit index per instance. Concatenate frames in instance order.
- view contains zero-based index, zoom (0.05 to 40), pan [x,y] in screen points, rotate (0 to 3 quarter turns), flip_h, flip_v, invert, cm (booleans), wl (null or [center,width]) and focus (null or group).
- Optional card field pair_angle_deg stores the intersection-based tip angle in degrees. Recompute it from the manual pair or the two automatic intersections in physical coordinates. Use atan2(distance from the chord midpoint to the lower ellipse crossing on the perpendicular bisector, half the chord length). Use original image coordinates, breaking a horizontal tie toward the left. The result is null for an unavailable pair or a midpoint outside or on the ellipse. The original ellipse acute_deg remains independent. The ellipse flag use_pair_angle selects the intersection arc after confirmation. Older cards can omit these fields.
- Each card contains image (one-based flattened index), frame (zero-based within file), source, circle, ellipse, unit (mm or px), diameter, major, minor, distance (nullable intersection chord), full and crop. Full preview images/0001.png uses the one-based image number padded to four digits. The JPEG labels/0001-0.jpg appends the zero-based group. Maximum 1000 cards.
- Each shape stores group, side (Rt, Lt or Unset), memo, kind (Circle or Ellipse), points, spacing (null or [row,column] mm per pixel), center, radii, angle (radians from +x to first radius, y down), optional manual (two points), labels and model (booleans), acute_deg (null for circles, degrees of atan2 of smaller and larger radii for ellipses). Optional measured_on is the local calendar date (YYYY-MM-DD) of the last geometry change to this shape. Optional measured_at is the local timestamp in YYYYMMDD-HHMMSS format. The card measurement date is the later known shape date. Missing dates stay unknown. Points are [x,y] from image origin in the stated unit. Lengths have no magnification correction.
- annotations contains [zero-based flattened index, shape, tag] tuples. Shape is a single-key object. Line, Rect, Ellipse and Arrow use [x1,y1,x2,y2] pixels. Angle uses three consecutive pairs, Cobb four. Point uses [x,y], Text uses [[x,y],string], Poly uses an array of points. Mask has x0,y0,w,h,off and alternating off/on row-major runs beginning with off. Tag has role (general 0), level, side, ap (nullable indices) and auto (boolean). Ordinary annotations use pixel coordinates. Keep tag fields intact on update.
- Update affected previews, fitted geometry and derived values together. Use a unique group per image and the same side, memo and spacing for both shapes. Keep at least one card or annotation. ZIP does not provide encryption.
