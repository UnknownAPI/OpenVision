# Standard library (`ov-std`)

The standard library is an ordinary extension (`openvision.std`): it depends
on `ov-core` only and registers everything through the public `Registrar`.
The table lists every node it registers; `crates/ov-cli/tests/cli.rs`
(`every_standard_node_is_documented`) fails when a node is missing here.
`ov nodes` prints the same information from the running registry.

Signatures read `input: Type = default → output: Type`. `T` is a type
parameter resolved per node instance
([type-system.md](type-system.md#generic-nodes-and-inference)).

| Node | Inputs | Outputs | Behaviour |
| --- | --- | --- | --- |
| `std.affine2d.fields` | value: std.affine2d | from: String, to: String, a: Float, b: Float, c: Float, d: Float, tx: Float, ty: Float | The fields of an Affine Transform. |
| `std.affine2d.from_points` | source: std.polygon, target: std.polygon | affine: std.affine2d | The affine transform taking the three vertices of Source exactly to those of Target, from Source's frame to Target's (`degenerate-transform` when collinear, `too-few-points` unless three each). docs/projective.md. |
| `std.affine2d.from_transform` | transform: std.transform2d | affine: std.affine2d | The affine transform of a similarity (also an implicit conversion). |
| `std.affine2d.invert` | affine: std.affine2d | inverse: std.affine2d | The inverse affine transform (`degenerate-transform` when singular). |
| `std.affine2d.make` | from: String, to: String, a: Float = 1.0, b: Float = 0.0, c: Float = 0.0, d: Float = 1.0, tx: Float = 0.0, ty: Float = 0.0 | value: std.affine2d | Builds an Affine Transform: x' = a·x + b·y + tx, y' = c·x + d·y + ty. |
| `std.affine2d.to_transform` | affine: std.affine2d, tolerance: Float = 1e-6 | transform: std.transform2d | The similarity an affine transform is, for a fixture; `not-a-similarity` when it shears, scales unevenly or mirrors. |
| `std.angle.convert` | value: std.angle, unit: std.angle.unit = "rad" | value: std.angle | The same Angle expressed in another unit. Equality and comparisons do not depend on the unit; this changes how the value is written and shown. |
| `std.angle.from_number` | number: Float, unit: std.angle.unit = "rad" | value: std.angle | Attaches a unit to a number, giving a Angle. |
| `std.angle.to_number` | value: std.angle, unit: std.angle.unit = "rad" | number: Float | The magnitude of a Angle in the chosen unit, as a plain number. |
| `std.area.convert` | value: std.area, unit: std.area.unit = "m2" | value: std.area | The same Area expressed in another unit. Equality and comparisons do not depend on the unit; this changes how the value is written and shown. |
| `std.area.from_number` | number: Float, unit: std.area.unit = "m2" | value: std.area | Attaches a unit to a number, giving a Area. |
| `std.area.to_number` | value: std.area, unit: std.area.unit = "m2" | number: Float | The magnitude of a Area in the chosen unit, as a plain number. |
| `std.blob.fields` | value: std.blob | label: Int, pixel_count: Int, area: std.pixel_area, contour_area: std.pixel_area, perimeter: std.pixel_length, centroid: std.point2d, bounds: std.rectangle, oriented_bounds: std.rotated_rectangle, width: std.pixel_length, height: std.pixel_length, orientation: std.angle, aspect_ratio: Float, circularity: Float, convex_area: std.pixel_area, solidity: Float, extent: Float, equivalent_diameter: std.pixel_length, holes: Int, touches_border: Bool, outline: std.polygon, mean_intensity/min_intensity/max_intensity/intensity_stddev: Optional<Float> | The fields of a Blob (docs/segmentation.md gives every formula). |
| `std.blob.make` | label: Int, pixel_count: Int, area: std.pixel_area, contour_area: std.pixel_area, perimeter: std.pixel_length, centroid: std.point2d, bounds: std.rectangle, oriented_bounds: std.rotated_rectangle, width: std.pixel_length, height: std.pixel_length, orientation: std.angle, aspect_ratio: Float, circularity: Float, convex_area: std.pixel_area, solidity: Float, extent: Float, equivalent_diameter: std.pixel_length, holes: Int, touches_border: Bool, outline: std.polygon, mean_intensity/min_intensity/max_intensity/intensity_stddev: Optional<Float> | value: std.blob | Builds a Blob from its fields: what a producer other than Blob Analysis (a model, an import) gives. |
| `std.calibration.fields` | value: std.calibration | frame: String, pixel_size: std.length, id: String, version: Int | The fields of a Calibration. |
| `std.calibration.make` | frame: String = "image", pixel_size: std.length, id: String = "", version: Int = 1 | value: std.calibration | Builds a Calibration from its fields. `id` and `version` identify it; an image is calibrated only with an identity (`std.image.calibrate`). |
| `std.caliper.find_edges` | image: Image, region: std.rotated_rectangle, fixture: Optional<std.fixture>, min_contrast = 10, smoothing = 1, sample_step = 0.5, projection_step = 1, border: std.caliper_border = clip, subpixel: std.subpixel_method = centroid, transition: std.edge_transition = either, selection: std.edge_selection = strongest, expected = 0, max_edges = 16 | edge: Optional<std.caliper_edge>, edges, found, count, status: std.caliper_status, candidates, profile: std.caliper_profile | Edges along an oriented rectangle (projection, Gaussian, gradient, subpixel). docs/calipers.md. |
| `std.caliper.find_pair` | the caliper inputs, first/second: std.edge_transition, min_width, max_width, nominal, selection: std.pair_selection = strongest, calibration: Optional<std.calibration> | pair: Optional<std.edge_pair>, width: Optional<std.pixel_length>, length: Optional<std.length>, found, pairs, status, candidates, profile | A width between two edges; never a zero width. docs/calipers.md. |
| `std.circle.fields` | value: std.circle | center: std.point2d, radius: Float | The fields of a Circle. |
| `std.circle.make` | center: std.point2d, radius: Float | value: std.circle | Builds a Circle from its fields. |
| `std.color_map.make` | kind: std.color_map.kind = heat, color: String = "#ff0000", low: String = "#00000000", classes: String = "", other: String = "" | color_map: std.color_map | A colour map for Draw Raster (ADR 0033): `single` (non-zero values in Colour), `palette` (classes written `value colour name; …`, values 0–255, at most 256; Other colours unlisted values, empty leaves them transparent), `gray`, `heat` (sequential), `diverging` or `two_colors` (Low to Colour). A malformed palette is an invalid input (`invalid-raster-overlay`). |
| `std.contour.fields` | value: std.contour | index: Int, parent: Optional<Int>, depth: Int, hole: Bool, outline: std.polygon, area: std.pixel_area, length: std.pixel_length | The fields of a Contour. |
| `std.contour.make` | index: Int, parent: Optional<Int>, depth: Int, hole: Bool, outline: std.polygon, area: std.pixel_area, length: std.pixel_length | value: std.contour | Builds a Contour from its fields. |
| `std.control.assert` | condition: Bool, message: String = "the assertion does not hold" | passed: Bool | Fails with the message when the condition is false (an invalid-input failure). Otherwise Passed is true; order other nodes after this one to make them depend on the condition. |
| `std.control.fail` | message: String = "this must not be reached", like: T | value: T | Always fails with the message (a processing failure) and never produces its output. For the branch of an If or Match that must not be reached: the output has the type the branch has to produce. |
| `std.control.require` | condition: Bool, value: T, message: String = "the requirement is not met" | value: T | Passes the value on when the condition is true and fails with the message when it is false (an invalid-input failure). |
| `std.convexity_defect.fields` | value: std.convexity_defect | start: std.point2d, end: std.point2d, deepest: std.point2d, depth: std.pixel_length, start_index: Int, end_index: Int, deepest_index: Int | The fields of a Convexity Defect. |
| `std.convexity_defect.make` | start: std.point2d, end: std.point2d, deepest: std.point2d, depth: std.pixel_length, start_index: Int, end_index: Int, deepest_index: Int | value: std.convexity_defect | Builds a Convexity Defect (drawn as the hull edge and its depth). |
| `std.descriptors.fields` | value: std.descriptors | algorithm: String, element: std.descriptor_element, metric: std.descriptor_metric, dimension: Int, count: Int, matrix: Optional<Image> | The fields of a descriptor set (ADR 0040). |
| `std.descriptors.from_matrix` | matrix: Image, algorithm: String, metric: std.descriptor_metric = l2 | descriptors: std.descriptors | Descriptors made elsewhere (embeddings): gray8 rows of packed bits or gray32f rows. |
| `std.descriptors.make` | algorithm, element, metric, dimension, count, matrix | value: std.descriptors | Builds a descriptor set; checked when matched (`invalid-descriptors`). |
| `std.draw` | value: T, color: String = "", label: String = "", line: String = "", fill: Bool = false | drawing: std.drawing | Draws a value that has an overlay (geometry, a region, a fixture, a drawing) in a colour (`#rgb`, `#rrggbb` or a name; empty keeps the drawn value's colour) and with a label. An expression on Colour gives conditional styling, e.g. `if ok then "green" else "red"`. A wrong colour is an invalid input. Values without an overlay draw nothing; a drawing has no handles. |
| `std.draw.dimension` | start: std.point2d, end: std.point2d, color: String = "", label: String = "", line: String = "", fill: Bool = false | drawing: std.drawing | A dimension line between two points of one frame, with end ticks and its length in pixels of the frame (two decimals) at the middle. Points of two frames are refused (`frame-mismatch`). |
| `std.draw.filter` | value: T, keep: std.draw.keep = shapes | drawing: std.drawing | Keeps only the shapes or only the rasters of what it draws. |
| `std.draw.heatmap` | field: Image, map: std.color_map.kind = heat, opacity: Float = 0.6, interpolation: std.image.interpolation = bilinear, auto_range: Bool = true, min: Float = 0, max: Float = 1 | drawing: std.drawing | A scalar field (8-bit or float; NaN is no value, transparent) drawn through a gradient over its finite min/max or the given range (values beyond take the end colours). The values stay readable at the pointer. |
| `std.draw.labels` | labels: Image, opacity: Float = 0.5 | drawing: std.drawing | A label image (gray32s, gray16 or gray8: 0 background, each positive value one region, negative ignored) drawn with a distinct, deterministic colour per label (`labels` raster kind and colour map; any number of labels). Never interpolated; the value under the pointer reads `label n`. |
| `std.draw.mask` | mask: Image, color: String = "#ff0000", opacity: Float = 0.5 | drawing: std.drawing | A binary mask (8-bit, non-zero inside) drawn as a raster overlay in one translucent colour. The mask is placed by its own pixel mapping (a mask of a crop or at another resolution lines up). Pixels are stored by the host, never serialized. |
| `std.draw.merge` | values: List<std.drawing>, color: String = "", label: String = "", line: String = "", fill: Bool = false | drawing: std.drawing | One drawing of several; each keeps its own style unless a colour, label, line or fill is given here. Line is `solid`, `dashed` or `dotted` (empty keeps the drawn value's); fill fills closed shapes, translucent (off keeps the drawn value's). A wrong line style is an invalid input. |
| `std.draw.opacity` | value: T, opacity: Float = 0.5 | drawing: std.drawing | Sets the opacity of the rasters and fills of what it draws (Set Overlay Style is `std.draw`: colour, label, line, fill). |
| `std.draw.raster` | image: Image, kind: std.raster.kind = categories, color_map: std.color_map, opacity: Float = 0.6, interpolation: std.image.interpolation = nearest, auto_range: Bool = true, min: Float = 0, max: Float = 1 | drawing: std.drawing | An image of values (`mask`, `categories`, `labels` or `field`) drawn through a colour map. Masks and categories are never interpolated: bilinear is refused (`invalid-raster-overlay`), so no class value is invented. |
| `std.draw.render` | image: Image, value: T, color: String = "#00ff00", omit_text: Bool = false | image: Image, omitted: List<String> | Renders the value's overlays (rasters below shapes; lines one pixel, dashed and dotted as drawn, translucent fills) into a new RGB image of the same size and pixel mapping. Deterministic; the input is not changed. Text cannot be rendered headlessly: it fails with `overlay-not-renderable` unless Omit text is on (then listed in Omitted); an overlay of another frame, or a raster of another acquisition, always fails. Float images are refused. |
| `std.draw.text` | at: std.point2d, text: String, color: String = "", label: String = "", line: String = "", fill: Bool = false | drawing: std.drawing | Text at a point, in the point's frame (a `std.sketch` in a drawing). |
| `std.draw.transform` | value: T, from: String, to: String, x: Float = 0, y: Float = 0, angle: Float = 0, scale: Float = 1 | drawing: std.drawing | Moves a drawing from frame From into frame To by a similarity (angle in degrees): shapes and rasters alike; a raster keeps its pixels, only its mapping changes. A drawing in another frame than From is an overlay error when drawn. |
| `std.feature_match.fields` | value: std.feature_match | query_index: Int, train_index: Int, rank: Int, distance: Float, ratio: Float | The fields of a match. |
| `std.feature_match.make` | query_index, train_index, rank, distance, ratio | value: std.feature_match | Builds a match. |
| `std.features.estimate_transform` | from_points: List<std.point2d>, to_points: List<std.point2d>, model = similarity, threshold = 3, min_inliers = 6, confidence = 0.995, max_iterations = 2000, seed = 0 | valid: Bool, registration: std.registration, transform: std.homography, affine: Optional<std.affine2d> | Seeded RANSAC with least-squares refit; no acceptable model is an invalid registration with a failure code. docs/features.md. |
| `std.features.match` | query: std.descriptors, train: std.descriptors, k = 1, ratio = 0.8, cross_check = false, max_distance: Optional<Float>, max_pairs = 100000000 | matches: List<std.feature_match>, count: Int | Exact brute-force matching (Hamming, L2, L1, cosine); kNN, ratio test, cross-check; `incompatible-descriptors`, `too-many-comparisons`. |
| `std.features.matched_points` | matches, query_keypoints, train_keypoints, best_only = true | query_points: List<std.point2d>, train_points: List<std.point2d> | Positions of matched keypoints as pairwise lists; `invalid-match-index`. |
| `std.features.select` | keypoints: List<std.keypoint>, descriptors: Optional<std.descriptors>, max_count = 0, min_response | keypoints, descriptors, count: Int | The strongest keypoints with their descriptor rows, strongest first. |
| `std.find.circle` | image, region: std.circle, fixture, calipers = 24, search_length = 20, caliper_width = 0 (curvature-limited), direction: std.search_direction, start_angle = 0, sweep = 360, the caliper and fit inputs | circle: Optional<std.circle>, the fit outputs, points, found_count, calipers, profiles (one caliper profile each, plotted) | Radial calipers on an expected circle, robust circle fit. docs/fitting.md. |
| `std.find.ellipse` | as `std.find.circle`, region: std.ellipse, calipers = 36 | ellipse: Optional<std.ellipse>, and the same | Calipers on rays from the expected ellipse's centre, robust ellipse fit. docs/fitting.md. |
| `std.find.line` | image, region: std.rotated_rectangle (line along its width, search across its height), fixture, calipers = 10, caliper_width = 0, direction, the caliper and fit inputs | line: Optional<std.line2d>, the fit outputs, points, found_count, calipers, profiles (one caliper profile each, plotted) | Calipers across an expected line, robust line fit. docs/fitting.md. |
| `std.find.rectangle` | image, region: std.rotated_rectangle, fixture, calipers = 6 per side, search_length = 20, caliper_width, direction, the caliper and fit inputs | rectangle: Optional<std.rotated_rectangle>, sides, side_status, corners, the fit outputs, points, found_count, calipers, profiles (one caliper profile each, plotted) | A robust line per side, the rectangle and corners from the four. docs/fitting.md. |
| `std.fit.circle` | points: List<std.point2d>, weights: Optional<List<Float>>, method: std.fit_method = ransac, inlier_distance = 1, min_inliers = 0, max_iterations = 500, seed = 1 | circle: Optional<std.circle>, valid, status: std.fit_status, inliers, outliers, residuals, inlier_count, rms, max_residual | Robust circle fit (geometric); no circle from collinear or too few points. docs/fitting.md. |
| `std.fit.ellipse` | as `std.fit.circle` | ellipse: Optional<std.ellipse>, and the same | Robust ellipse fit (Halíř–Flusser, geometric residuals). docs/fitting.md. |
| `std.fit.line` | as `std.fit.circle` | line: Optional<std.line2d>, and the same | Robust line fit (total least squares). docs/fitting.md. |
| `std.fixture.fields` | value: std.fixture | pose: std.transform2d, source: Optional<Int> | The fields of a Fixture. |
| `std.fixture.found_in` | pose: std.transform2d, image: Image | fixture: std.fixture | A dynamic fixture from a pose found in an image (for example built from features with `std.transform.from_points`): the pose must map into the image's frame, and the fixture fits only images of the same acquisition. |
| `std.fixture.locate` | mask: Image, frame: String = "part", min_area: Int = 1, orient: Bool = true | fixture: std.fixture, area: Int | A dynamic fixture from the foreground (non-zero) pixels of a mask: the origin of the fixture frame is their centroid, its x axis their principal axis, pointing towards the longer tail of the part. Fails with `localization-failed` when there are fewer foreground pixels than Minimum Area, and with `localization-ambiguous` when Orient is set and the region has no distinct axis (a disc). There is no fallback to an earlier pose. |
| `std.fixture.make` | pose: std.transform2d, source: Optional<Int> | value: std.fixture | Builds a Fixture from its fields. |
| `std.fixture.nest` | parent: std.fixture, pose: std.transform2d | fixture: std.fixture | A fixture placed relative to another: Pose maps the child frame into the parent fixture's frame. The result maps the child frame into the image and keeps the parent's source, so it is as static or dynamic as the parent. Fails with `frame-mismatch` unless Pose maps into the parent's fixture frame. |
| `std.fixture.pose_for` | fixture: std.fixture, image: Image | transform: std.transform2d | The transform from the fixture frame into the frame of the image, after checking that the fixture belongs to the image: the image must be in the fixture's image frame (`frame-mismatch`) and, for a dynamic fixture, of the same acquisition (`stale-fixture`). |
| `std.frame_tree.fields` | value: std.frame_tree | transforms: List<std.transform2d> | The fields of a Frame Tree. |
| `std.frame_tree.make` | transforms: List<std.transform2d> | value: std.frame_tree | Builds a Frame Tree from its fields. |
| `std.frames.resolve` | tree: std.frame_tree, from: String, to: String | transform: std.transform2d | The transform from frame From to frame To through their nearest common ancestor in the tree (the identity when they are the same frame). Fails with `frame-unknown` for a frame the tree does not have and `frame-unreachable` when the two frames have no common ancestor. |
| `std.geometry.angle_between_lines` | a: std.line2d, b: std.line2d | angle: std.angle | The angle from the direction of A to the direction of B, in [0°, 180°]. For undirected lines, the acute angle is the smaller of it and 180° minus it. |
| `std.geometry.circle_properties` | circle: std.circle | diameter: Float, circumference: Float, area: Float | The diameter, circumference and area of a circle. |
| `std.geometry.circle_through_points` | a: std.point2d, b: std.point2d, c: std.point2d | circle: std.circle | The circle through three points. Fails when they are collinear. |
| `std.geometry.distance` | a: std.point2d, b: std.point2d | distance: Float | The distance between two points. |
| `std.geometry.fit_circle` | points: List<std.point2d> | circle: std.circle, rms: Float | The circle that best fits the points (algebraic least squares) and the root mean square of the radial distances. Needs at least three points that are not collinear. |
| `std.geometry.fit_line` | points: List<std.point2d> | line: std.line2d, rms: Float | The line that best fits the points, minimising the squared perpendicular distances, and the root mean square of those distances. Needs at least two distinct points. |
| `std.geometry.intersect_lines` | a: std.line2d, b: std.line2d | point: Optional<std.point2d> | The point where two lines cross; none when they are parallel. |
| `std.geometry.line_through` | a: std.point2d, b: std.point2d | line: std.line2d | The line through A towards B. Fails when the points coincide. |
| `std.geometry.midpoint` | a: std.point2d, b: std.point2d | point: std.point2d | The point halfway between A and B. |
| `std.geometry.point_line_distance` | point: std.point2d, line: std.line2d | distance: Float | The signed distance of a point from a line: positive on the left of its direction (counter-clockwise side), negative on the right. |
| `std.geometry.polygon_properties` | polygon: std.polygon | area: Float, perimeter: Float, centroid: std.point2d | The area, perimeter and centroid of a polygon. The area is positive whatever the orientation of the vertices. For a polygon without area the centroid is the mean of its vertices. |
| `std.geometry.project_point` | point: std.point2d, line: std.line2d | point: std.point2d | The point of the line closest to the given point. |
| `std.geometry.rectangle_corners` | rectangle: std.rectangle | polygon: std.polygon | The rectangle as a polygon of its four corners, counter-clockwise. |
| `std.geometry.rotate` | point: std.point2d, center: std.point2d, angle: std.angle | point: std.point2d | The point rotated about a center by an angle, counter-clockwise. |
| `std.geometry.rotated_rectangle_corners` | rectangle: std.rotated_rectangle | polygon: std.polygon | The rotated rectangle as a polygon of its four corners, counter-clockwise. |
| `std.geometry.segment_properties` | segment: std.segment2d | length: Float, angle: std.angle, midpoint: std.point2d | The length of a segment, the angle of its direction from start to end (in (−180°, 180°]) and its midpoint. |
| `std.geometry.translate` | point: std.point2d, offset: std.vector2d | point: std.point2d | The point moved by a vector. |
| `std.geometry.vector_between` | from: std.point2d, to: std.point2d | vector: std.vector2d | The displacement from one point to another. |
| `std.homography.compose` | first: std.homography, second: std.homography | homography: std.homography | First then Second (`frame-mismatch` unless they chain). |
| `std.homography.fields` | value: std.homography | from: String, to: String, h00 … h22: Float | The fields of a Homography. |
| `std.homography.from_points` | source: std.polygon, target: std.polygon | homography: std.homography | The homography taking the four vertices of Source exactly to those of Target, in Rust (no OpenCV needed); `degenerate-transform` when three points are collinear. docs/projective.md. |
| `std.homography.invert` | homography: std.homography | inverse: std.homography | The inverse homography (`degenerate-transform` when singular). |
| `std.homography.make` | from: String, to: String, h00 … h22: Float (identity by default) | value: std.homography | Builds a Homography (normalised to h22 = 1 where possible). Transforms and affine transforms convert to it implicitly. |
| `std.homography.map_point` | homography: std.homography, point: std.point2d | point: std.point2d | The point in the `to` frame; `frame-mismatch` unless it is in `from`, `invalid-geometry` behind the projection. |
| `std.homography.map_polygon` | homography: std.homography, polygon: std.polygon | polygon: std.polygon | Every vertex mapped into the `to` frame; fails like Map Point by Homography. |
| `std.image.calibrate` | image: Image, calibration: std.calibration | image: Image | Attaches a calibration (the physical size of a unit of the image's frame) to the image, so viewers and agents can show physical lengths and areas. The pixels are shared. Fails with `calibration-mismatch` when the calibration is for another frame and `invalid-calibration` when it has no identity or no positive size. |
| `std.image.center_crop` | image: Image, width: Int, height: Int | image: Image | The Width × Height pixels at the centre of the image (an odd leftover pixel is cut on the right and bottom). Keeps frame and source. A crop larger than the image is `invalid-size`. |
| `std.image.info` | image: Image | width: Int, height: Int, format: String, channels: Int, frame: String, origin: Point2D | What an image is: size, pixel format, channels, frame and origin (showcase G1). |
| `std.image.count_nonzero` | image: Image | count: Int, total: Int | Counts the non-zero pixels of a grayscale image. |
| `std.image.crop` | image: Image, rectangle: std.rectangle | image: Image | The pixels whose centres lie inside an axis-aligned rectangle given in the image's frame, clipped to the image. The crop keeps the frame and source and records its offset as its origin, so positions found in it are in the frame's coordinates. Fails with `roi-outside-image` when no pixel is covered and `frame-mismatch` when the rectangle is in another frame. |
| `std.image.letterbox` | image: Image, width: Int, height: Int, fill: Float = 0, interpolation: std.image.interpolation = "bilinear" | image: Image, scale: Float, left: Int, top: Int | Scales the image to fit Width × Height keeping its aspect ratio and pads the rest with Fill, centred (an odd leftover pixel goes to the right and bottom). The result keeps the frame and source: positions found in it map back to the original image exactly (ADR 0050). Scale, Left and Top say where the content is. |
| `std.image.load` | path: String, frame: String = "image", keep_depth: Bool = false | image: Image | Loads a PNG, JPEG, BMP or PNM file. 8-bit gray, RGB and RGBA keep their layout; with Keep 16-bit Depth a 16-bit gray file is a `gray16` image with its values unchanged, otherwise it and other pixel types become 8-bit RGB (docs/image-interoperability.md). Relative paths resolve against the run's base directory. Fails with `image-not-found` when the file does not exist and `image-unreadable` when it cannot be read or decoded. Hosts read files the same way with `ov_std::read_image` (dataset thumbnails). |
| `std.image.map_frame` | image: Image, transform: std.transform2d | image: Image | The same pixels, placed in another frame through a transform from the image's frame (for example the inverse of a fixture's pose, to place an image in the part's frame). No pixel is resampled. A calibration is dropped: it described the units of the old frame. Fails with `frame-mismatch` when the transform does not start in the image's frame. |
| `std.image.pad` | image: Image, left: Int = 0, top: Int = 0, right: Int = 0, bottom: Int = 0, fill: Float = 0 | image: Image | Adds margins of Fill around the image. Keeps frame and source: the original pixels stay where they were in the frame. |
| `std.image.placement` | image: Image | frame: String, origin: std.point2d, source: Int | Where an image is: the frame of its pixel coordinates, the position of the corner of pixel (0, 0) in it, and the source (the identity of the acquisition the pixels came from, shared by images derived from it). |
| `std.image.remap` | image: core.image, table: std.remap_table, interpolation: std.image.interpolation, fill: core.float | image: core.image, mask: core.image | Fills the table's grid from an image. docs/mappings.md. |
| `std.image.remap_table` | like: core.image, mapping: std.mapping, width: core.int, height: core.int, origin_x: core.float, origin_y: core.float, step: core.float | table: std.remap_table, coverage: core.float | Computes where every pixel of a result comes from, for images of the size and placement of the one given. docs/mappings.md. |
| `std.image.resize` | image: Image, width: Int, height: Int, interpolation: std.image.interpolation = "bilinear" | image: Image | Resamples the image to a new width and height. The result keeps the frame, source and calibration; its pixels are scaled in the frame, so positions found in it are in the frame's coordinates and its view links to the original's. |
| `std.image.rotate` | image: Image, angle: std.angle, interpolation: std.image.interpolation = "bilinear" | image: Image | Turns the image about its centre, counter-clockwise as people see it, into the bounding box of the turned image; uncovered pixels are 0 (NaN for a float field). Keeps frame, source and calibration: the pixels are rotated in the frame. |
| `std.image.set_frame` | image: Image, frame: String | image: Image | The same pixels (shared, not copied) declared to be in another coordinate frame, for example the name of the camera that took them. Origin and source are kept. |
| `std.image.threshold` | image: Image, threshold: Int = 128, mode: std.image.threshold_mode = "binary" | image: Image | Compares every pixel of a grayscale image with a level. In the default mode pixels above the level become 255 and all others 0. |
| `std.image.to_gray8` | image: Image, low: Float? = none, high: Float? = none | image: Image, low: Float, high: Float, nan: Int | Maps one channel of any depth onto gray8: `low` → 0, `high` → 255, linear, rounded, clamped; without limits the image's finite min and max. NaN → 0, counted. Colour is refused (`unsupported-format`). Showcase G2: an anomaly map or a gray16 image for the 8-bit nodes. |
| `std.image.to_grayscale` | image: Image | image: Image | Converts RGB or RGBA to 8-bit grayscale (BT.601 luma). Alpha is ignored. |
| `std.image.warp` | image: core.image, mapping: std.mapping, width: core.int, height: core.int, origin_x: core.float, origin_y: core.float, step: core.float, interpolation: std.image.interpolation, fill: core.float | image: core.image, mask: core.image | The image seen in the frame a mapping leads to: undistorted, rectified onto a plane, unrolled. docs/mappings.md. |
| `std.inspect.bead` | image, path: std.polygon, closed = false, search_length = 20, fixture: Optional<std.fixture>, samples = 20, caliper_width = 0 (the spacing), min_contrast = 10, first/second: std.edge_transition = either, min_width = 0, max_width = 10⁶ (candidate range), selection: std.pair_selection = strongest, nominal, smoothing, sample_step, projection_step, subpixel, lower = 0, upper = 10⁶, max_offset = 10⁶ (tolerance) | samples: List<std.width_sample>, widths: List<Float>, statistics: Optional<std.width_statistics>, all_within: Bool, calipers: List<std.rotated_rectangle>, missing: List<std.path_segment>, longest_missing: Float, continuous: Bool | Bead along a path: width and displacement (offset) per caliper, invalid samples with their status, violations, missing segments (wrapping on a closed path). docs/inspection-tools.md. |
| `std.inspect.gaps` | image, region: std.rotated_rectangle (calipers along its width, searching across), fixture: Optional<std.fixture>, samples = 20, caliper_width = 0 (the spacing), min_contrast = 10, first/second: std.edge_transition = either, min_width = 0, max_width = 10⁶ (candidate range), selection: std.pair_selection = strongest, nominal, smoothing, sample_step, projection_step, subpixel, lower = 0, upper = 10⁶, max_offset = 10⁶ (tolerance) | samples: List<std.width_sample>, widths: List<Float>, statistics: Optional<std.width_statistics>, all_within: Bool, calipers: List<std.rotated_rectangle> | Distributed gap or width measurement; invalid samples are kept with their status, never a width of 0. docs/inspection-tools.md. |
| `std.inspect.golden` | image, reference: Image, registration: std.golden_registration = same_frame, alignment: Optional<std.transform2d> (reference frame → image frame), care: Optional<Image> (reference grid), tolerance = 40, polarity: std.deviation_polarity = either, min_area = 5, brightness: std.golden_brightness = absolute, min_coverage = 0.9 | status: std.golden_status, compared: Bool, difference: Optional<Image>, defects: Optional<Image> (mask), regions: List<std.blob>, statistics: Optional<std.golden_statistics> | Golden-image comparison, gray8, bilinear: evidence without a verdict; no alignment when asked for (`registration_failed`) or too little overlap (`insufficient_overlap`) gives no evidence. docs/inspection-tools.md. |
| `std.inspect.presence` | image, regions: List<std.rotated_rectangle>, fixture: Optional<std.fixture>, measure: std.presence_measure = mean_intensity, threshold = 128, present_min = 128, present_max = 255, min_coverage = 0.9 | items: List<std.presence_item>, present: Int, absent: Int, unknown: Int, complete: Bool | Presence of the components of an assembly: present, absent, or unknown when too little of a region is on the image. docs/inspection-tools.md. |
| `std.inspect.surface` | image, care: Optional<Image>, background_size = 31 (odd), tolerance = 25, min_area = 5, scratch_elongation = 4, scratch_length = 15 | defects: List<std.defect>, mask: Image, contrast: Image, statistics: std.surface_statistics | Bright spots, dark spots and scratches against the local background (no reference, no learned model); defect ratio as contamination. docs/inspection-tools.md. |
| `std.keypoint.fields` | value: std.keypoint | position: std.point2d, size: std.pixel_length, angle: std.angle, oriented: Bool, response: Float, octave: Int | The fields of a keypoint (drawn as a circle with its orientation). |
| `std.keypoint.make` | position, size, angle, oriented, response, octave | value: std.keypoint | Builds a keypoint. |
| `std.length.convert` | value: std.length, unit: std.length.unit = "m" | value: std.length | The same Length expressed in another unit. Equality and comparisons do not depend on the unit; this changes how the value is written and shown. |
| `std.length.from_number` | number: Float, unit: std.length.unit = "m" | value: std.length | Attaches a unit to a number, giving a Length. |
| `std.length.to_number` | value: std.length, unit: std.length.unit = "m" | number: Float | The magnitude of a Length in the chosen unit, as a plain number. |
| `std.line2d.fields` | value: std.line2d | origin: std.point2d, direction: std.vector2d | The fields of a Line. |
| `std.line2d.make` | origin: std.point2d, direction: std.vector2d | value: std.line2d | Builds a Line from its fields. |
| `std.list.all` | list: List<Bool> | result: Bool | True when every item is true (also for an empty list). |
| `std.list.any` | list: List<Bool> | result: Bool | True when at least one item is true. |
| `std.list.append` | list: List<T>, item: T | result: List<T> | The list with one more item at its end. |
| `std.list.concat` | a: List<T>, b: List<T> | result: List<T> | The items of A followed by those of B. |
| `std.list.contains` | list: List<T>, item: T | result: Bool where T: equatable | True when an item of the list equals Item. |
| `std.list.empty` |  | list: List<T> | A list without elements. Choose the element type in the inspector. |
| `std.list.first` | list: List<T> | item: Optional<T> | The first item, or none for an empty list. |
| `std.list.get` | list: List<T>, index: Int = 0 | item: Optional<T> | The item at a zero-based index, or none when the index is outside the list. |
| `std.list.last` | list: List<T> | item: Optional<T> | The last item, or none for an empty list. |
| `std.list.length` | list: List<T> | result: Int | The number of items in a list. |
| `std.list.max` | list: List<T> | item: Optional<T> where T: comparable | The largest item, or none for an empty list. |
| `std.list.min` | list: List<T> | item: Optional<T> where T: comparable | The smallest item, or none for an empty list. |
| `std.list.range` | start: Int = 0, count: Int | list: List<Int> | The integers Start, Start + 1, … — Count of them. |
| `std.list.reverse` | list: List<T> | result: List<T> | The items in the opposite order. |
| `std.list.single` | item: T | list: List<T> | A list holding one item. |
| `std.list.sort` | list: List<T>, descending: Bool = false | result: List<T> where T: comparable | The items in ascending order (descending on request). Equal items keep their relative order. Floats are ordered totally: NaN sorts after every number. |
| `std.list.sum` | list: List<T> | result: T where T: numeric | The sum of the items; zero for an empty list. Fails when an integer sum overflows or a float sum is not finite. |
| `std.logic.and` | a: Bool, b: Bool | result: Bool | True when both inputs are true. |
| `std.logic.equal` | a: T, b: T | result: Bool where T: equatable | True when A and B are the same value. Works for every type that can be compared for equality; an integer and a float are compared as floats. |
| `std.logic.not` | value: Bool | result: Bool | Inverts a boolean. |
| `std.logic.not_equal` | a: T, b: T | result: Bool where T: equatable | True when A and B differ. |
| `std.logic.or` | a: Bool, b: Bool | result: Bool | True when at least one input is true. |
| `std.logic.select` | condition: Bool, if_true: T, if_false: T | result: T | If True when the condition holds, otherwise If False. Both inputs are always computed: this chooses between two values, it does not skip work. |
| `std.logic.xor` | a: Bool, b: Bool | result: Bool | True when exactly one input is true. |
| `std.mapping.compose` | first: std.mapping, second: std.mapping | mapping: std.mapping | First, then Second. docs/mappings.md. |
| `std.mapping.info` | mapping: std.mapping | from: core.string, to: core.string, class: core.string, physical: core.bool, unit: core.string, valid_region: undefined<std.polygon>, calibration: core.string | What is known about a mapping: its frames, what it does to geometry, its unit, its valid region and the calibration it comes from. docs/mappings.md. |
| `std.mapping.invert` | mapping: std.mapping | inverse: std.mapping | The mapping read backwards, for example from the measurement plane into the raw image, through the lens distortion. docs/mappings.md. |
| `std.mapping.local_scale` | mapping: std.mapping, at: std.point2d, extrapolate: core.bool | largest: core.float, smallest: core.float, area_factor: core.float, mirrored: core.bool | What the mapping does in the neighbourhood of a position, from its Jacobian: how much it enlarges lengths and areas there. docs/mappings.md. |
| `std.mapping.map_circle` | mapping: std.mapping, circle: std.circle, tolerance: core.float, extrapolate: core.bool | ellipse: undefined<std.ellipse>, outline: std.polygon | The image of a circle: an ellipse up to a projective mapping (a circle only under a similarity). docs/mappings.md. |
| `std.mapping.map_ellipse` | mapping: std.mapping, ellipse: std.ellipse, tolerance: core.float, extrapolate: core.bool | ellipse: undefined<std.ellipse>, outline: std.polygon | The image of an ellipse: an ellipse up to a projective mapping. docs/mappings.md. |
| `std.mapping.map_line` | mapping: std.mapping, line: std.line2d | line: std.line2d | The image of an infinite line: exact up to a projective mapping. docs/mappings.md. |
| `std.mapping.map_point` | mapping: std.mapping, point: std.point2d, extrapolate: core.bool | point: std.point2d, extrapolated: core.bool | The position of a point in the frame the mapping leads to. docs/mappings.md. |
| `std.mapping.map_points` | mapping: std.mapping, points: undefined<std.point2d>, extrapolate: core.bool, drop_outside: core.bool | points: undefined<std.point2d>, dropped: core.int | Maps a list of points, such as measured edge points: fit the mapped points to measure in the new frame. docs/mappings.md. |
| `std.mapping.map_polygon` | mapping: std.mapping, polygon: std.polygon, tolerance: core.float, extrapolate: core.bool | polygon: std.polygon | The image of a polygon: exact up to a projective mapping; under a nonlinear one its edges are subdivided to follow the curves. docs/mappings.md. |
| `std.mapping.map_pose` | mapping: std.mapping, pose: std.transform2d, rigid: core.bool, extrapolate: core.bool | pose: std.transform2d, exact: core.bool | A component's pose (a Transform from the part to the image) in the frame the mapping leads to: its position, and its direction at that position. docs/mappings.md. |
| `std.mapping.map_region` | mapping: std.mapping, region: std.region, tolerance: core.float, extrapolate: core.bool | region: std.region | The image of a region with its holes, contour by contour: a region defined in millimetres on the plane into the raw image (with an inverted calibration), or a measured region onto the plane. docs/mappings.md. |
| `std.mapping.map_segment` | mapping: std.mapping, segment: std.segment2d, tolerance: core.float, extrapolate: core.bool | segment: std.segment2d, path: undefined<std.point2d>, straight: core.bool | The images of the end points and of what lies between them. docs/mappings.md. |
| `std.mapping.map_vector` | mapping: std.mapping, vector: std.vector2d | vector: std.vector2d | A displacement in the new frame. docs/mappings.md. |
| `std.mapping.polar` | center: std.point2d, inner_radius: core.float, outer_radius: core.float, start: std.angle, sweep: std.angle, width: core.int, height: core.int, logarithmic: core.bool, to: core.string | mapping: std.mapping | Unrolls rings around a centre: x along the angle, y along the radius, in pixels of the unrolled image. docs/mappings.md. |
| `std.math.abs` | value: Float | result: Float | The magnitude of the value. |
| `std.math.add` | a: Float, b: Float | result: Float | A + B. |
| `std.math.ceil` | value: Float | result: Int | The smallest integer not below the value. |
| `std.math.clamp` | value: Float, low: Float, high: Float | result: Float | The value limited to the range from Low to High. Fails when Low is greater than High or a bound is not a number. |
| `std.math.divide` | a: Float, b: Float | result: Float | A ÷ B. Fails when B is zero. |
| `std.math.floor` | value: Float | result: Int | The largest integer not above the value. |
| `std.math.greater_or_equal` | a: Float, b: Float | result: Bool | A ≥ B. |
| `std.math.greater_than` | a: Float, b: Float | result: Bool | A > B. |
| `std.math.less_or_equal` | a: Float, b: Float | result: Bool | A ≤ B. |
| `std.math.less_than` | a: Float, b: Float | result: Bool | A < B. |
| `std.math.max` | a: Float, b: Float | result: Float | The larger of A and B. |
| `std.math.min` | a: Float, b: Float | result: Float | The smaller of A and B. |
| `std.math.multiply` | a: Float, b: Float | result: Float | A × B. |
| `std.math.round` | value: Float | result: Int | The nearest integer; halves round away from zero. Fails when the value is not finite or outside the integer range. |
| `std.math.subtract` | a: Float, b: Float | result: Float | A − B. |
| `std.matrix.add` | a: std.matrix, b: std.matrix | matrix: std.matrix | A + B, element by element. docs/matrices.md. |
| `std.matrix.cholesky` | matrix: std.matrix | l: std.matrix | A = L · Lᵀ for a symmetric positive definite matrix (a covariance of full rank). docs/matrices.md. |
| `std.matrix.covariance` | observations: std.matrix, estimator: std.statistics.estimator, weights: undefined<core.float> | covariance: std.matrix, correlation: undefined<std.matrix>, mean: undefined<core.float> | The covariance of observations: one observation per row, one variable per column. docs/matrices.md. |
| `std.matrix.determinant` | matrix: std.matrix | value: core.float | The determinant of a square matrix: the factor by which it scales areas (2 × 2) or volumes (3 × 3). docs/matrices.md. |
| `std.matrix.diagonal` | values: undefined<core.float> | matrix: std.matrix | The given numbers on the diagonal, zeros elsewhere: a covariance of independent quantities, for example. docs/matrices.md. |
| `std.matrix.eigen_symmetric` | matrix: std.matrix | values: undefined<core.float>, vectors: std.matrix | Eigenvalues and orthonormal eigenvectors of a symmetric matrix such as a covariance, descending. docs/matrices.md. |
| `std.matrix.eigenvalues` | matrix: std.matrix | real: undefined<core.float>, imaginary: undefined<core.float> | The eigenvalues of a square matrix, real and imaginary parts, by descending real part, then imaginary part. docs/matrices.md. |
| `std.matrix.element` | matrix: std.matrix, row: core.int, column: core.int | value: core.float | One element, by row and column counted from 0. docs/matrices.md. |
| `std.matrix.from_homography` | transform: std.homography | matrix: std.matrix, from: core.string, to: core.string | The 3 × 3 matrix of a homography (or of an affine transform or a similarity) on column vectors (x, y, 1), with its frames. docs/matrices.md. |
| `std.matrix.from_tensor` | tensor: core.tensor | matrix: std.matrix | Reads a two-dimensional f32 or f64 tensor as a matrix [rows, columns], sharing its memory. docs/matrices.md. |
| `std.matrix.from_values` | rows: core.int, columns: core.int, values: undefined<core.float> | matrix: std.matrix | A matrix from its elements, row after row. docs/matrices.md. |
| `std.matrix.identity` | size: core.int | matrix: std.matrix | Ones on the diagonal, zeros elsewhere. docs/matrices.md. |
| `std.matrix.inverse` | matrix: std.matrix, maximum_condition: core.float | matrix: std.matrix | The inverse of a square matrix. docs/matrices.md. |
| `std.matrix.least_squares` | a: std.matrix, b: std.matrix, weights: undefined<core.float>, tolerance: core.float, minimum_norm: core.bool | x: std.matrix, residuals: std.matrix, rms: core.float, rank: core.int, condition: undefined<core.float> | X minimising |A · X − B| for an overdetermined system, through the singular value decomposition, optionally weighted. docs/matrices.md. |
| `std.matrix.multiply` | a: std.matrix, b: std.matrix | matrix: std.matrix | The matrix product A · B: A has as many columns as B has rows. docs/matrices.md. |
| `std.matrix.multiply_vector` | matrix: std.matrix, vector: undefined<core.float> | result: undefined<core.float> | The product of a matrix and a column vector. docs/matrices.md. |
| `std.matrix.norm` | matrix: std.matrix, norm: std.matrix.norm_kind | value: core.float | The size of a matrix in the chosen norm. docs/matrices.md. |
| `std.matrix.part` | matrix: std.matrix, row: core.int, rows: core.int, column: core.int, columns: core.int | matrix: std.matrix | Consecutive rows and columns, sharing the memory of the matrix. docs/matrices.md. |
| `std.matrix.pseudoinverse` | matrix: std.matrix, tolerance: core.float | matrix: std.matrix, rank: core.int | The Moore–Penrose pseudoinverse. docs/matrices.md. |
| `std.matrix.qr` | matrix: std.matrix | q: std.matrix, r: std.matrix | A = Q · R with orthonormal columns in Q and an upper triangular R whose diagonal is not negative. docs/matrices.md. |
| `std.matrix.rank` | matrix: std.matrix, tolerance: core.float | rank: core.int, condition: undefined<core.float>, full_rank: core.bool | How many independent rows a matrix has, and how strongly it amplifies relative errors, from its singular values. docs/matrices.md. |
| `std.matrix.scale` | matrix: std.matrix, factor: core.float | matrix: std.matrix | Every element multiplied by a number. docs/matrices.md. |
| `std.matrix.solve` | a: std.matrix, b: std.matrix, maximum_condition: core.float | x: std.matrix, condition: core.float | X with A · X = B for a square A (LU with pivoting). docs/matrices.md. |
| `std.matrix.subtract` | a: std.matrix, b: std.matrix | matrix: std.matrix | A − B, element by element. docs/matrices.md. |
| `std.matrix.svd` | matrix: std.matrix | u: std.matrix, singular_values: undefined<core.float>, vt: std.matrix | A = U · diag(S) · Vᵀ with S descending. docs/matrices.md. |
| `std.matrix.to_homography` | matrix: std.matrix, from: core.string, to: core.string | transform: std.homography | Reads a 3 × 3 matrix as the homography between two named frames. docs/matrices.md. |
| `std.matrix.to_list` | matrix: std.matrix | values: undefined<core.float>, rows: core.int, columns: core.int | The elements row after row, with the size (up to 100 000 elements). docs/matrices.md. |
| `std.matrix.to_tensor` | matrix: std.matrix, order: std.matrix.order | tensor: core.tensor | The elements as a contiguous tensor in the chosen memory order. docs/matrices.md. |
| `std.matrix.trace` | matrix: std.matrix | value: core.float | The sum of the diagonal of a square matrix. docs/matrices.md. |
| `std.matrix.transpose` | matrix: std.matrix | matrix: std.matrix | Rows become columns. docs/matrices.md. |
| `std.mask.from_image` | image: Image | mask: std.mask, pixels: Int | The set pixels of a gray8 mask image as a mask value, which can be published, stored in an annotation and drawn. The pixels of the image must lie on those of its frame: those of a crop do, those of a resized or turned image do not (`mask-not-aligned`). |
| `std.mask.to_image` | mask: std.mask, image: Image | image: Image | A gray8 image of the size and frame of the given image: 255 where the mask is set, 0 elsewhere. |
| `std.measure.area` | roi: std.region, calibration: std.calibration | area: std.area | The physical area of a region through the calibration of its frame, in the square of the pixel size's unit (square metres where there is none). Fails with `calibration-mismatch` when the calibration is for another frame. |
| `std.measure.distance` | a: std.point2d, b: std.point2d, calibration: std.calibration | distance: std.length | The physical distance between two points of one frame, through the calibration of that frame, in the unit of its pixel size. Fails with `calibration-mismatch` when the calibration is for another frame. |
| `std.measure.foreground_area` | image: Image, roi: std.region, fixture: Optional<std.fixture>, clipping: std.roi.clipping = "clip", calibration: std.calibration | area: std.area, pixels: std.pixel_area | The area of the foreground (non-zero pixels) of a gray8 mask inside a region, through the calibration of the image's frame: the pixel count times the square of the pixel size. The region is placed through the fixture if one is given. Fails with `calibration-mismatch` when the calibration is for another frame than the image's. |
| `std.measure.pixel_area` | roi: std.region | area: std.pixel_area | The area of a region (even-odd rule) in square units of its frame (square pixels for an image frame). Geometric, not a pixel count: see `std.roi.statistics`. |
| `std.measure.pixel_distance` | a: std.point2d, b: std.point2d | distance: std.pixel_length | The distance between two points of one frame, in units of that frame (pixels for an image frame). Fails with `frame-mismatch` for points in different frames. |
| `std.measure.within_tolerance` | value: Q, nominal: Q, below: Q, above: Q | ok: Bool, deviation: Q where Q: quantity | Whether a measured quantity lies in [nominal − below, nominal + above], and its deviation from the nominal value in the unit of the measurement. Outside is `false`, a rejected part; a measurement that failed makes this node fail, an invalid inspection. Negative tolerances fail with `invalid-tolerance`. |
| `std.optional.is_present` | optional: Optional<T> | result: Bool | True when the optional holds a value. |
| `std.optional.none` |  | optional: Optional<T> | An optional that holds nothing. Choose the value type in the inspector. |
| `std.optional.require` | optional: Optional<T> | value: T | The held value. Fails when there is none, which makes everything that depends on it invalid rather than rejected. |
| `std.optional.some` | value: T | optional: Optional<T> | An optional that holds the value. |
| `std.optional.unwrap_or` | optional: Optional<T>, fallback: T | value: T | The held value, or Fallback when there is none. |
| `std.pattern.assess` | matches: List<std.pattern_match>, expected = 1, margin = 0.05 | outcome: std.match_outcome, pose: Optional<std.transform2d> | The outcome of any matcher's matches (none, found, competing, multiple); Pose only for `found`. docs/pattern-matching.md. |
| `std.pattern.find_shape` | image: Image, model: std.pattern_model, region: Optional<std.rectangle>, min/max angle, angle_step = 0 (auto), min/max scale, scale_step, min_score = 0.6, min_coverage = 0.3, polarity: std.edge_polarity = same, min_contrast = 10, max_matches = 1, min_distance, ambiguity_margin = 0.05, max_features = 128, max_poses = 20000, levels = -1 | matches: List<std.pattern_match>, best, found, count, evidence: List<std.shape_evidence>, outcome: std.match_outcome, pose: Optional<std.transform2d> | Edge (gradient-orientation) matching, coarse to fine, least-squares subpixel fit; Pose only for one clear match (`too-many-poses`, `pattern-without-edges`, `too-many-levels`, `frame-mismatch`). docs/pattern-matching.md. |
| `std.pattern.load` | path: String | model: std.pattern_model | Loads a pattern model file (`*.ovpattern.json`, saved with `ov pattern save`) and checks its checksum (`pattern-not-found`, `invalid-pattern-file`, `checksum-mismatch`). |
| `std.pattern.train` | image: Image, region: std.rectangle, origin: Optional<std.point2d>, mask: Optional<Image>, name = pattern, frame = pattern, version = 1 | model: std.pattern_model | Prepares a pattern model (gray8; `pattern-too-small`, `pattern-without-contrast`). docs/pattern-matching.md. |
| `std.pattern_match.fields` | value: std.pattern_match | model, position, angle, scale, score, pose: std.transform2d, rank, source | The fields of a pattern match (drawn as axes with the score). |
| `std.pattern_match.make` | model, position, angle, scale, score, pose, rank, source | value: std.pattern_match | Builds a pattern match. |
| `std.pattern_model.fields` | value: std.pattern_model | name, version, algorithm, frame, template: Image, mask: Optional<Image>, origin, region, source, checksum | The fields of a pattern model (ADR 0041). |
| `std.pattern_model.make` | name, version, algorithm, frame, template, mask, origin, region, source, checksum | value: std.pattern_model | Builds a pattern model. |
| `std.pixel_area.convert` | value: std.pixel_area, unit: std.pixel_area.unit = "px2" | value: std.pixel_area | The same Pixel Area expressed in another unit. Equality and comparisons do not depend on the unit; this changes how the value is written and shown. |
| `std.pixel_area.from_number` | number: Float, unit: std.pixel_area.unit = "px2" | value: std.pixel_area | Attaches a unit to a number, giving a Pixel Area. |
| `std.pixel_area.to_number` | value: std.pixel_area, unit: std.pixel_area.unit = "px2" | number: Float | The magnitude of a Pixel Area in the chosen unit, as a plain number. |
| `std.pixel_length.convert` | value: std.pixel_length, unit: std.pixel_length.unit = "px" | value: std.pixel_length | The same Pixel Length expressed in another unit. Equality and comparisons do not depend on the unit; this changes how the value is written and shown. |
| `std.pixel_length.from_number` | number: Float, unit: std.pixel_length.unit = "px" | value: std.pixel_length | Attaches a unit to a number, giving a Pixel Length. |
| `std.pixel_length.to_number` | value: std.pixel_length, unit: std.pixel_length.unit = "px" | number: Float | The magnitude of a Pixel Length in the chosen unit, as a plain number. |
| `std.point2d.fields` | value: std.point2d | x: Float, y: Float, frame: String | The fields of a Point. |
| `std.point2d.make` | x: Float, y: Float, frame: String = "image" | value: std.point2d | Builds a Point from its fields. |
| `std.polygon.fields` | value: std.polygon | vertices: List<std.point2d> | The fields of a Polygon. |
| `std.polygon.make` | vertices: List<std.point2d> | value: std.polygon | Builds a Polygon from its fields. |
| `std.quantity.abs` | value: Q | result: Q where Q: quantity | The magnitude of the quantity without its sign, in the same unit. |
| `std.quantity.add` | a: Q, b: Q | result: Q where Q: quantity | A + B, in the unit of A. Both have the same quantity type. |
| `std.quantity.divide` | value: Q, divisor: Float | result: Q where Q: quantity | The quantity divided by a plain number, in the same unit. Fails when the divisor is zero. |
| `std.quantity.ratio` | a: Q, b: Q | result: Float where Q: quantity | A ÷ B as a plain number; both have the same quantity type, so the units cancel. Fails when B is zero. |
| `std.quantity.scale` | value: Q, factor: Float | result: Q where Q: quantity | The quantity multiplied by a plain number, in the same unit. |
| `std.quantity.subtract` | a: Q, b: Q | result: Q where Q: quantity | A − B, in the unit of A. Both have the same quantity type. |
| `std.rectangle.fields` | value: std.rectangle | center: std.point2d, width: Float, height: Float | The fields of a Rectangle. |
| `std.rectangle.make` | center: std.point2d, width: Float, height: Float | value: std.rectangle | Builds a Rectangle from its fields. |
| `std.region.fields` | value: std.region | frame: String, contours: List<std.polygon> | The fields of a Region. |
| `std.region.make` | frame: String = "image", contours: List<std.polygon> | value: std.region | Builds a Region from its fields. |
| `std.registration.fields` | value: std.registration | valid, failure, model, transform, correspondences, inliers, inlier_ratio, rms_residual, max_residual, score, iterations, inlier_mask | The fields of a registration result (ADR 0040). |
| `std.registration.make` | valid, failure, model, transform, … | value: std.registration | Builds a registration result. |
| `std.residual_statistics.fields` | value: std.residual_statistics | count: core.int, bias: core.float, standard_deviation: undefined<core.float>, rms: core.float, mean_absolute: core.float, maximum_absolute: core.float | The fields of a Residual Statistics. docs/mappings.md. |
| `std.residual_statistics.make` | count: core.int, bias: core.float, standard_deviation: undefined<core.float>, rms: core.float, mean_absolute: core.float, maximum_absolute: core.float | value: std.residual_statistics | Builds a Residual Statistics from its fields. docs/mappings.md. |
| `std.roi.mask` | image: Image, roi: std.region, fixture: Optional<std.fixture>, clipping: std.roi.clipping = "clip" | mask: Image, pixels: Int, visible: Float | A gray8 mask of the image: 255 where a pixel's centre is inside the region, 0 elsewhere. The region is placed through the fixture if one is given. Outputs the number of pixels and the visible fraction of the region. |
| `std.roi.place` | roi: std.region, fixture: std.fixture, image: Image | roi: std.region | The region in the frame of the image, placed through the fixture, which is checked against the image (`frame-mismatch`, `stale-fixture`). |
| `std.roi.properties` | roi: std.region | area: Float, bounds: std.rectangle, contours: Int | The area of a region (even-odd rule, in square units of its frame), its axis-aligned bounding rectangle and its number of contours. A region without vertices has area 0 and a zero-size bounding rectangle at the origin. |
| `std.roi.statistics` | image: Image, roi: std.region, fixture: Optional<std.fixture>, clipping: std.roi.clipping = "clip" | pixels: Int, nonzero: Int, mean: Float, visible: Float | Gray-level statistics of a gray8 image inside a region: the number of pixels, how many are not zero (foreground of a mask) and their mean. The region is placed through the fixture if one is given. |
| `std.rotated_rectangle.fields` | value: std.rotated_rectangle | center: std.point2d, width: Float, height: Float, angle: std.angle | The fields of a Rotated Rectangle. |
| `std.rotated_rectangle.make` | center: std.point2d, width: Float, height: Float, angle: std.angle = {"unit": "deg", "value": 0.0} | value: std.rotated_rectangle | Builds a Rotated Rectangle from its fields. |
| `std.segment.blobs` | labels: Image, intensity: Optional<Image> = none, connectivity: std.segment.connectivity = eight, min_area: Float = 0, max_area: Float = max, min_circularity/max_circularity, min_aspect/max_aspect, min_orientation/max_orientation (°), min_mean/max_mean, exclude_border: Bool = false, order: std.segment.blob_order = label, max_count: Int = 0, keep_rejected: Bool = false | blobs: List<std.blob>, count: Int, labels: Image, rejected: List<std.blob> | Blob analysis (docs/segmentation.md): measures every region of a label image, or of a mask labelled first, in the image's frame, keeps those within every range (and off the border when asked), orders them (label, area either way, left to right, top to bottom) and keeps at most Max Count. Labels is the label image measured (the mask labelled, gray32s). Rejected regions are listed only with Keep Rejected. A minimum above its maximum is `invalid-range`; an intensity image of another size or frame `size-mismatch` / `frame-mismatch`. |
| `std.segment.colour_class.fields` | value: std.segment.colour_class | name: String, red: Int, green: Int, blue: Int, tolerance: Float | The fields of a Colour Class. |
| `std.segment.colour_class.make` | name: String = "", red: Int, green: Int, blue: Int, tolerance: Float = 15 | value: std.segment.colour_class | Builds a Colour Class from its fields. |
| `std.segment.colours` | image: Image, classes: List<std.segment.colour_class> | labels: Image, areas: List<Int> | The number of the nearest colour class for every pixel (gray32s; 0: farther from each than its tolerance), by the CIE 1976 difference in L\*a\*b\* (D65). Lightness counts, so even lighting matters. |
| `std.segment.grow` | image: Image, seeds: List<std.point2d>, tolerance: Float = 10, criterion: std.segment.grow_criterion = seed, connectivity: std.segment.connectivity = four, within: Optional<Image> = none, maximum_area: Int = 0 | labels: Image, areas: List<Int> | Region growing from points: touching pixels whose value is within Tolerance of the seed, of the region's mean or of the neighbour they are reached from. The first region that reaches a pixel keeps it; a seed outside grows nothing. |
| `std.segment.label` | mask: Image, connectivity: std.segment.connectivity = eight | labels: Image, count: Int | Connected components of a gray8 mask as a gray32s label image (0 background, 1… in scan order of each region's first pixel), with the mask's frame and source. Deterministic; any number of regions. |
| `std.segment.label_mask` | labels: Image, label: Int = 1 | mask: Image | A gray8 mask (255 inside) of one label of a label image. |
| `std.segment.markers` | seeds: Image, background: Optional<Image> = none | markers: Image, background_label: Int, count: Int | Watershed markers: seed labels 1…n (a mask is labelled first), sure background n + 1, 0 to decide; `invalid-markers` when a pixel is both. docs/segmentation.md. |
| `std.segment.select` | labels: Image, blobs: List<std.blob> | mask: Image | A gray8 mask of the regions whose labels are those of the blobs (what Blob Analysis kept). |
| `std.segment.thin_edges` | horizontal: Image, vertical: Image, minimum: Float = 0 | magnitude: Image, edges: Image | Non-maximum suppression by itself: the magnitude of a gradient where it is largest along its own direction, 0 elsewhere. Takes the signed derivatives. |
| `std.segment2d.fields` | value: std.segment2d | start: std.point2d, end: std.point2d | The fields of a Segment. |
| `std.segment2d.make` | start: std.point2d, end: std.point2d | value: std.segment2d | Builds a Segment from its fields. |
| `std.statistics.correlation` | x: undefined<core.float>, y: undefined<core.float>, estimator: std.statistics.estimator | covariance: core.float, correlation: undefined<core.float> | The covariance and Pearson's correlation of two lists of equal length. docs/matrices.md. |
| `std.statistics.fields` | value: std.statistics | count: core.int, skipped: core.int, sum: core.float, mean: core.float, variance: undefined<core.float>, standard_deviation: undefined<core.float>, degrees_of_freedom: core.float, minimum: core.float, maximum: core.float, median: core.float, mad: core.float, robust_deviation: core.float, rms: core.float, mean_absolute: core.float | The fields of a Statistics. docs/matrices.md. |
| `std.statistics.make` | count: core.int, skipped: core.int, sum: core.float, mean: core.float, variance: undefined<core.float>, standard_deviation: undefined<core.float>, degrees_of_freedom: core.float, minimum: core.float, maximum: core.float, median: core.float, mad: core.float, robust_deviation: core.float, rms: core.float, mean_absolute: core.float | value: std.statistics | Builds a Statistics from its fields. docs/matrices.md. |
| `std.statistics.quantiles` | values: undefined<core.float>, shares: undefined<core.float> | quantiles: undefined<core.float> | The values below which the given shares of the observations lie, interpolated linearly between neighbours (type 7). docs/matrices.md. |
| `std.statistics.residuals` | values: undefined<core.float>, references: undefined<core.float> | statistics: std.residual_statistics, residuals: undefined<core.float> | Compares values with references of the same length: bias, deviation, RMS, mean absolute and maximum error. docs/matrices.md. |
| `std.statistics.summary` | values: undefined<core.float>, estimator: std.statistics.estimator, weights: undefined<core.float>, skip_invalid: core.bool | statistics: std.statistics, mean: core.float, standard_deviation: undefined<core.float> | Count, mean, deviation, median, MAD, extremes, RMS and mean magnitude of a list of numbers, optionally weighted. docs/matrices.md. |
| `std.tensor.abs` | tensor: Tensor | tensor: Tensor | \|x\| elementwise; checked for integers (\|−128\| is not an i8). |
| `std.tensor.argmax` | tensor: Tensor, axis: Int = -1, keep_dims: Bool = false | tensor: Tensor | The index (i64) of the largest element along an axis; the first on ties; a NaN is chosen first, as in NumPy. |
| `std.tensor.argmin` | tensor: Tensor, axis: Int = -1, keep_dims: Bool = false | tensor: Tensor | The index (i64) of the smallest element along an axis; the first on ties; a NaN is chosen first, as in NumPy. |
| `std.tensor.broadcast` | tensor: Tensor, shape: List<Int> | tensor: Tensor | A view of the tensor repeated to a larger shape by NumPy's rules (axes of length 1 repeat). Nothing is copied. |
| `std.tensor.cast` | tensor: Tensor, element: std.tensor.element = "f32", saturate: Bool = false | tensor: Tensor | Converts every element to another type. Float to integer rounds to nearest, ties to even. A value outside the target's range (or an infinity) is `out-of-range` unless Saturate clamps it; NaN to an integer is always `out-of-range`. Casting to bool is refused: compare instead. |
| `std.tensor.clamp` | tensor: Tensor, min: Float, max: Float | tensor: Tensor | Limits every element to [Min, Max]; NaN stays NaN. For an integer tensor the bounds are rounded inwards and must be representable. |
| `std.tensor.compare` | comparison: std.tensor.comparison = "greater", a: Tensor, b: Tensor | tensor: Tensor | A bool tensor: a compared with b elementwise (same element type, broadcast). Comparisons with NaN are false, except not equal. |
| `std.tensor.concatenate` | tensors: List<Tensor>, axis: Int = 0 | tensor: Tensor | Joins tensors of one element type along an existing axis; the other axes must agree. |
| `std.tensor.dequantize` | tensor: Tensor, scale: Float, zero_point: Int = 0 | tensor: Tensor | Scale × (stored − Zero Point) as f32, for an integer tensor of a quantised model. |
| `std.tensor.element_at` | tensor: Tensor, index: List<Int> | value: Float | The element at an index (one entry per axis) as a float; 64-bit integers beyond 2^53 are rounded. |
| `std.tensor.elementwise` | operation: std.tensor.operation = "add", a: Tensor, b: Tensor | tensor: Tensor | Adds, subtracts, multiplies, divides, or takes the minimum or maximum of two tensors of the same element type (`element-type-mismatch` otherwise: cast first), broadcast by NumPy's rules. Integer arithmetic is checked (`integer-overflow`, `division-by-zero`); floats follow IEEE 754. |
| `std.tensor.from_image` | image: Image, layout: std.tensor.layout = "hwc", batch: Bool = false | tensor: Tensor | The image's pixels as a tensor: HWC [height, width, channel] or CHW [channel, height, width], with a leading batch axis of 1 if asked. Element types: gray8, rgb8 and rgba8 → u8; gray16 → u16; gray32s → i32; gray32f → f32. Channels keep their order (red first) and alpha is kept; nothing is normalised or cast. The tensor keeps the image's frame and source for the way back. |
| `std.tensor.from_integers` | values: List<Int>, shape: List<Int>, element: std.tensor.element = "i64" | tensor: Tensor | An integer tensor from exact 64-bit integers in C order; each must be in the element type's range (`out-of-range`). |
| `std.tensor.from_values` | values: List<Float>, shape: List<Int>, element: std.tensor.element = "f32" | tensor: Tensor | A tensor of the given shape from numbers in C order (last axis fastest). Each value must be exactly representable in the element type: integral and in range for integers, 0 or 1 for bool (`out-of-range`); floats round once. A count that differs from the shape is `shape-mismatch`. |
| `std.tensor.full` | shape: List<Int>, element: std.tensor.element = "f32", value: Float = 0 | tensor: Tensor | A tensor of one shape with every element equal to Value (0 by default: zeros). |
| `std.tensor.gather` | tensor: Tensor, axis: Int = 0, indices: List<Int> | tensor: Tensor | The slices at the given indices along an axis, in that order (channel selection or reordering: [2, 1, 0] along the channel axis). |
| `std.tensor.normalize` | tensor: Tensor, mean: List<Float>, std: List<Float>, axis: Int = -1 | tensor: Tensor | (x − mean) ÷ std per position along Axis (per channel: the channel axis), for a float tensor. Give one value for all, or one per position along the axis. The statistics are the model's convention: nothing is assumed. |
| `std.tensor.permute` | tensor: Tensor, order: List<Int> | tensor: Tensor | Reorders the axes: result axis i is input axis order[i] ([2, 0, 1] turns HWC into CHW). A view: nothing is copied. |
| `std.tensor.quantize` | tensor: Tensor, scale: Float, zero_point: Int = 0, element: std.tensor.element = "u8" | tensor: Tensor | round(x ÷ Scale) + Zero Point (ties to even), saturated to u8 or i8, for a float tensor. The result records its scale and zero point. NaN is `out-of-range`. |
| `std.tensor.range` | start: Float = 0, end: Float, step: Float = 1, element: std.tensor.element = "f32" | tensor: Tensor | The one-axis tensor start, start + step, … before end. |
| `std.tensor.reduce` | tensor: Tensor, reduction: std.tensor.reduction = "sum", axes: List<Int> = [], keep_dims: Bool = false | tensor: Tensor | Combines the elements along the listed axes (all when empty): sum, mean, minimum, maximum or standard deviation. Sums of integers are checked i64 (u64 for u64); means and deviations of integers are f64; floats accumulate in f64 and keep their type. The minimum or maximum of nothing is `empty-reduction`. |
| `std.tensor.reshape` | tensor: Tensor, shape: List<Int> | tensor: Tensor | The same elements in another shape (C order); one dimension may be −1 and is inferred. Shares the elements when they are contiguous. |
| `std.tensor.scale_offset` | tensor: Tensor, scale: Float = 1, offset: Float = 0 | tensor: Tensor | x × Scale + Offset for every element of a float tensor (1/255 maps u8 values, cast to f32, onto 0 to 1). |
| `std.tensor.select` | condition: Tensor, a: Tensor, b: Tensor | tensor: Tensor | Elementwise condition ? a : b, with the condition a bool tensor and a and b of one element type, all broadcast together. |
| `std.tensor.shape` | tensor: Tensor | shape: List<Int>, rank: Int, count: Int, element: std.tensor.element | The tensor's shape, rank, element count and element type. |
| `std.tensor.sigmoid` | tensor: Tensor | tensor: Tensor | 1 ÷ (1 + e^−x) for every element of a float tensor. |
| `std.tensor.slice` | tensor: Tensor, axis: Int = 0, start: Int = 0, end: Int, step: Int = 1 | tensor: Tensor | Elements start, start + step, … before end along one axis; negative bounds count from the end and bounds beyond the axis are clamped (as in Python); the step is at least 1. A view. Slicing an image's height or width drops its placement. |
| `std.tensor.softmax` | tensor: Tensor, axis: Int = -1 | tensor: Tensor | exp(x) ÷ Σ exp(x) along an axis of a float tensor (computed in f64 with the maximum subtracted). Turns scores into values that sum to 1; they are only probabilities if the model was trained and calibrated for it. |
| `std.tensor.split` | tensor: Tensor, axis: Int = 0, sizes: List<Int> | tensors: List<Tensor> | Cuts a tensor along an axis into parts of the given sizes, which add up to the axis length. The parts are views. |
| `std.tensor.squeeze` | tensor: Tensor, axes: List<Int> = [] | tensor: Tensor | Removes axes of length 1: the listed ones (an error if one is longer), or all of them when the list is empty. A view. |
| `std.tensor.stack` | tensors: List<Tensor>, axis: Int = 0 | tensor: Tensor | Joins tensors of one shape and element type along a new axis (a batch, say). |
| `std.tensor.statistics` | tensor: Tensor | min: Float, max: Float, mean: Float, std_dev: Float, nan: Int, infinite: Int | Minimum and maximum (NaN excluded, infinities included), mean and population standard deviation of the finite elements, and the counts of NaN and infinite elements. Reads every element; NaN where undefined. |
| `std.tensor.threshold` | tensor: Tensor, threshold: Float, inclusive: Bool = true | tensor: Tensor | A bool tensor: element ≥ Threshold (or > when not inclusive). NaN is false. |
| `std.tensor.to_image` | tensor: Tensor, layout: std.tensor.layout = "hwc" | image: Image | A tensor laid out as HWC or CHW (rank 2 for one channel, rank 4 with a batch of 1) as an image, where a pixel format holds it exactly: u8 with 1, 3 or 4 channels, or one channel of u16, i32 or f32. Anything else is `unsupported-conversion`: cast or select channels first. A tensor made from an image (or computed elementwise from one) is placed in the image's frame again. |
| `std.tensor.to_list` | tensor: Tensor, limit: Int = 10000 | values: List<Float> | Every element in C order as a list of floats, for small tensors (class scores, a box). More elements than Limit is `too-many-elements`. |
| `std.tensor.top_k` | tensor: Tensor, axis: Int = -1, k: Int, largest: Bool = true | values: Tensor, indices: Tensor | The K largest (or smallest) elements along an axis, sorted, with their indices (i64). Ties keep the lower index first; NaN ranks above every number. |
| `std.tensor.unsqueeze` | tensor: Tensor, axis: Int = 0 | tensor: Tensor | Inserts an axis of length 1 at Axis of the result (0 = first, −1 = last). A view. |
| `std.time.convert` | value: std.time, unit: std.time.unit = "s" | value: std.time | The same Time expressed in another unit. Equality and comparisons do not depend on the unit; this changes how the value is written and shown. |
| `std.time.from_number` | number: Float, unit: std.time.unit = "s" | value: std.time | Attaches a unit to a number, giving a Time. |
| `std.time.to_number` | value: std.time, unit: std.time.unit = "s" | number: Float | The magnitude of a Time in the chosen unit, as a plain number. |
| `std.transform.apply_circle` | transform: std.transform2d, circle: std.circle | circle: std.circle | The circle mapped by the transform from its `from` frame into its `to` frame. Fails with `frame-mismatch` when the circle is not in the `from` frame. |
| `std.transform.apply_line` | transform: std.transform2d, line: std.line2d | line: std.line2d | The line mapped by the transform from its `from` frame into its `to` frame. Fails with `frame-mismatch` when the line is not in the `from` frame. |
| `std.transform.apply_point` | transform: std.transform2d, point: std.point2d | point: std.point2d | The point mapped by the transform from its `from` frame into its `to` frame. Fails with `frame-mismatch` when the point is not in the `from` frame. |
| `std.transform.apply_polygon` | transform: std.transform2d, polygon: std.polygon | polygon: std.polygon | The polygon mapped by the transform from its `from` frame into its `to` frame. Fails with `frame-mismatch` when the polygon is not in the `from` frame. |
| `std.transform.apply_region` | transform: std.transform2d, region: std.region | region: std.region | The region mapped by the transform from its `from` frame into its `to` frame. Fails with `frame-mismatch` when the region is not in the `from` frame. |
| `std.transform.apply_rotated_rectangle` | transform: std.transform2d, rectangle: std.rotated_rectangle | rectangle: std.rotated_rectangle | The rotated rectangle mapped by the transform from its `from` frame into its `to` frame. Fails with `frame-mismatch` when the rotated rectangle is not in the `from` frame. |
| `std.transform.apply_segment` | transform: std.transform2d, segment: std.segment2d | segment: std.segment2d | The segment mapped by the transform from its `from` frame into its `to` frame. Fails with `frame-mismatch` when the segment is not in the `from` frame. |
| `std.transform.apply_vector` | transform: std.transform2d, vector: std.vector2d | vector: std.vector2d | The vector mapped by the transform from its `from` frame into its `to` frame. Fails with `frame-mismatch` when the vector is not in the `from` frame. |
| `std.transform.compose` | first: std.transform2d, second: std.transform2d | transform: std.transform2d | The transform that applies First, then Second: from the `from` frame of First to the `to` frame of Second. Fails with `frame-mismatch` unless First ends in the frame where Second starts. |
| `std.transform.from_points` | origin: std.point2d, x_axis: std.point2d, frame: String | transform: std.transform2d | The pose of a new frame whose origin is Origin and whose x axis points towards X Axis Point, as the transform from the new frame to the frame of the points (scale 1). Fails when the points coincide. |
| `std.transform.invert` | transform: std.transform2d | inverse: std.transform2d | The transform in the opposite direction: from `to` back to `from`. |
| `std.transform2d.fields` | value: std.transform2d | from: String, to: String, x: Float, y: Float, angle: std.angle, scale: Float | The fields of a Transform. |
| `std.transform2d.make` | from: String, to: String, x: Float = 0.0, y: Float = 0.0, angle: std.angle = {"unit": "deg", "value": 0.0}, scale: Float = 1.0 | value: std.transform2d | Builds a Transform from its fields. |
| `std.value.identity` | value: T | result: T | Passes its input through unchanged. Gives a constant, a variable or an expression an output port, so that it can be inspected or published. |
| `std.vector2d.fields` | value: std.vector2d | x: Float, y: Float, frame: String | The fields of a Vector. |
| `std.vector2d.make` | x: Float, y: Float, frame: String = "image" | value: std.vector2d | Builds a Vector from its fields. |

Calibration and physical measurement are an extension of their own,
`openvision.calibration`, whose nodes start with `calib.`:
[calibration.md](calibration.md). `ov nodes` lists them.

## Expression functions

Functions that [expressions](expressions.md) can call. They are registered by
`ov-std` like its nodes; an extension adds its own the same way. `t` is a
type parameter: `max(a: t, b: t) -> t` accepts any two values of one
comparable type, and an integer next to a float is converted to float.

A function that cannot compute its result fails, which fails the evaluation
of the expression (see [expressions.md](expressions.md#evaluation-failures)).
A float result that is infinite or not a number is always a failure.

| Signature | Description |
| --- | --- |
| `abs(x: core.int) -> core.int` | Absolute value. |
| `abs(x: core.float) -> core.float` | Absolute value. |
| `atan2(y: core.float, x: core.float) -> core.float` | Angle in radians of the point (`x`, `y`), from -π to π. |
| `ceil(x: core.float) -> core.int` | The smallest integer not below `x`. |
| `clamp(x: t, low: t, high: t) -> t` | `x` limited to the range from `low` to `high`. Fails if `low` is above `high`. |
| `concat(a: core.list<t>, b: core.list<t>) -> core.list<t>` | The elements of `a` followed by those of `b`. |
| `contains(items: core.list<t>, value: t) -> core.bool` | Whether an element equals `value`. |
| `contains(text: core.string, part: core.string) -> core.bool` | Whether `part` occurs in `text`. |
| `count(items: core.list<t>, value: t) -> core.int` | Number of elements equal to `value` (`t` equatable). |
| `cos(x: core.float) -> core.float` | Cosine of an angle in radians. |
| `exp(x: core.float) -> core.float` | e raised to the power `x`. |
| `first(items: core.list<t>) -> core.optional<t>` | The first element; absent for an empty list. |
| `floor(x: core.float) -> core.int` | The largest integer not above `x`. |
| `hypot(x: core.float, y: core.float) -> core.float` | Length of the hypotenuse: the distance of (`x`, `y`) from the origin. |
| `is_some(value: core.optional<t>) -> core.bool` | Whether an optional value is present. |
| `largest(items: core.list<t>) -> core.optional<t>` | The largest element; absent for an empty list. |
| `last(items: core.list<t>) -> core.optional<t>` | The last element; absent for an empty list. |
| `length(items: core.list<t>) -> core.int` | Number of elements. |
| `length(text: core.string) -> core.int` | Number of characters. |
| `ln(x: core.float) -> core.float` | Natural logarithm. Fails unless `x` is above zero. |
| `lower(text: core.string) -> core.string` | `text` in lower case (Unicode rules). |
| `magnitude(value: t) -> core.float` | The number of a quantity in the unit it is written in (5 mm gives 5.0); `t` a quantity type. See `unit`. |
| `max(a: t, b: t) -> t` | The larger of two values. |
| `mean(items: core.list<core.float>) -> core.float` | Arithmetic mean of the elements. Fails for an empty list. |
| `min(a: t, b: t) -> t` | The smaller of two values. |
| `pow(base: core.float, exponent: core.float) -> core.float` | `base` raised to the power `exponent`. |
| `replace(text: core.string, from: core.string, to: core.string) -> core.string` | Every occurrence of `from` replaced by `to`, exactly as written (case-sensitive, left to right, without overlaps); `from` must not be empty. Nothing is treated as equivalent unless the expression says so: `replace(code, "O", "0")` is a decision of the workflow, never a global rule. |
| `round(x: core.float) -> core.int` | The nearest integer; halves round away from zero. |
| `sin(x: core.float) -> core.float` | Sine of an angle in radians. |
| `smallest(items: core.list<t>) -> core.optional<t>` | The smallest element; absent for an empty list. |
| `sqrt(x: core.float) -> core.float` | Square root. Fails for a negative number. |
| `sum(items: core.list<core.int>) -> core.int` | Sum of the elements; 0 for an empty list. |
| `sum(items: core.list<core.float>) -> core.float` | Sum of the elements; 0 for an empty list. |
| `to_string(value: core.int) -> core.string` | The integer as text. |
| `to_string(value: core.float) -> core.string` | The number as text, in the shortest form that reads back as the same number. |
| `to_string(value: core.bool) -> core.string` | `true` or `false`. |
| `to_string(value: t) -> core.string` | The identifier of an enum's variant, e.g. `good` for `#good` (`t` an enum type: capability `enumeration`). |
| `trim(text: core.string) -> core.string` | `text` without white space at its start and end. |
| `unit(value: t) -> core.string` | The identifier of the unit a quantity is written in, e.g. `mm`. |
| `upper(text: core.string) -> core.string` | `text` in upper case (Unicode rules; ß becomes SS). |

`min`, `max`, `clamp`, `smallest` and `largest` need a comparable type
(numbers and strings, for example); `contains` on a list needs an equatable
one. `crates/ov-cli/tests/cli.rs` (`every_standard_function_is_documented`)
fails when a signature is missing from this table.

## Semantics worth knowing

- **These are data operations, not control flow.** Every input of a node is
  computed before the node runs. `std.logic.select` chooses between two
  values that both exist; it does not skip the work of the branch not taken.
  Lazy branching and loops are outside this milestone.
- **Lists and optionals are immutable.** `append`, `concat`, `reverse` and
  `sort` return new lists that share their elements (images are not copied).
- **Absence is a value.** `get`, `first`, `last`, `min` and `max` return an
  optional and yield none instead of failing. `std.optional.require` turns
  none into a failed node, which makes dependent outputs *invalid*
  (the inspection failed), not *rejected*.
- **Ordering is total.** Sorting, `min` and `max` order floats by IEEE total
  order: NaN is greater than every number and equal to itself. Sorting is
  stable.
- **Arithmetic.** The `std.math` nodes work on floats with IEEE 754
  semantics, except that `divide` fails on a zero divisor. `round`, `floor`
  and `ceil` produce integers and fail for non-finite values or values
  outside the 64-bit range instead of saturating. `std.list.sum` keeps the
  element type; an integer sum fails on overflow, a float sum fails when it
  is not finite. `std.list.range` creates at most 1 000 000 items.
- **Equality** (`std.logic.equal`, `std.list.contains`) is structural and
  available for every type with the `equatable` capability. An integer and a
  float are compared as floats (the integer is converted on the way in).
- **Structures.** Field access and construction nodes are generated per
  structure type by the extension that owns the type
  (`Registrar::register_struct_nodes`: `<type id>.make`, `<type id>.fields`).
  `<type id>.make` checks the invariants of the type and fails with an
  invalid-input error when the fields violate one.
- **Quantities** ([ADR 0021](adr/0021-quantities-and-geometry.md),
  [type-system.md](type-system.md#quantities-and-units)). The library
  registers `std.length` (m, cm, mm, µm, nm, in), `std.area` (m², cm², mm²,
  µm²), `std.angle` (rad, °, mrad), `std.time` (s, ms, µs, min),
  `std.pixel_length` (px) and `std.pixel_area` (px²). Each has a unit
  enumeration `<type id>.unit` and the generated nodes `from_number`,
  `to_number` and `convert`. The `std.quantity` nodes work on any quantity
  type, including those of other extensions, and keep the unit of their
  first operand. Products of different quantities (length × length) are not
  provided yet. A pixel length is a different dimension from a length:
  converting between them needs a calibration, which is a later milestone.
- **Geometry.** `std.point2d`, `std.vector2d`, `std.segment2d`, `std.line2d`,
  `std.circle`, `std.rectangle` (axis-aligned), `std.rotated_rectangle` and
  `std.polygon` are structure types with invariants (finite coordinates, a
  non-zero line direction, no negative radius or size, at least three
  polygon vertices), listed in the catalog with each type. Coordinates and
  lengths are floats in the units of the coordinate frame they are given
  in. Every point and vector names that frame (`frame`, default `image`, the
  pixel frame of the inspected image); a composite shape is in the frame of
  its points, which must agree. Operations on several shapes require one
  frame and fail with the error code `frame-mismatch` otherwise. Angles are
  `std.angle` quantities, counter-clockwise from the x axis for a y axis
  pointing up (clockwise on screen in image coordinates, where y points
  down). `fit_line` minimises perpendicular distances;
  `fit_circle` is the algebraic (Kåsa) fit, which is unbiased for points
  spread around the whole circle and biased towards smaller radii for short
  arcs.
- **Frames and transforms** ([ADR 0022](adr/0022-frames-and-transforms.md)).
  `std.transform2d` maps coordinates expressed in its `from` frame to
  coordinates expressed in its `to` frame:
  `p_to = scale · R(angle) · p_from + (x, y)`; read the other way it is the
  pose of `from` in `to`. `compose(first, second)` applies First then
  Second and requires First to end where Second starts; `invert` reverses
  the direction; `apply_*` maps a shape that is in the `from` frame (an
  axis-aligned rectangle converts implicitly to a rotated one, since a
  rotation does not keep it axis-aligned). `std.frame_tree` lists
  child→parent transforms; its invariant rejects a frame with two parents
  and cycles, and `std.frames.resolve` gives the transform between any two
  frames through their nearest common ancestor. Failures carry the codes
  `frame-mismatch`, `frame-unknown`, `frame-unreachable`,
  `degenerate-transform`, `inconsistent-frames` and `invalid-transform`.
- **Image metadata and fixtures** ([ADR 0023](adr/0023-fixtures-and-image-metadata.md)).
  Every image carries the frame of its pixel coordinates (default `image`),
  the position of the corner of pixel (0, 0) in it (non-zero for a crop) and
  a source identifying the acquisition (a hash of its pixels). Grayscale and
  threshold keep all three; crop keeps frame and source and moves the
  origin, so positions found in a crop are in the full image's coordinates;
  an image made by an operation that does not pass them on is a new source.
  `std.fixture` is the pose of a part frame in an image frame plus the
  source it was found in (none for a static fixture). `locate` takes the
  centroid and principal axis of a mask's foreground, pointing towards the
  heavier tail; `nest` places a frame relative to a fixture;
  `pose_for(fixture, image)` is the checked way to a transform and fails
  with `stale-fixture` for another acquisition.
- **Regions of interest** ([ADR 0024](adr/0024-regions-and-extension-dependencies.md)).
  `std.region` is a frame and a list of polygon contours filled by the
  even-odd rule, so a contour inside another is a hole. Rectangles, rotated
  rectangles, circles (256 vertices) and polygons convert to it implicitly,
  so any of them, or an extension's shape with a conversion, can be bound
  to a region port from a constant, a variable or an upstream node. A
  region in the image's frame is used as it is; one in another frame needs
  a fixture, which places it (`frame-mismatch` without one, `stale-fixture`
  for another acquisition). Rasterization takes a pixel when its centre is
  inside: pixel (i, j) has its centre at (origin + i + ½, origin + j + ½),
  boundaries are half-open, so regions sharing an edge share no pixel.
  Clipping is a parameter: `clip` (default) keeps the visible part and
  reports the visible fraction; `require_inside` fails with
  `roi-outside-image` unless every pixel is in the image. A region with no
  pixel at all is `roi-empty`; a region off the image is always
  `roi-outside-image`, never an empty result.
- **Overlays** ([ADR 0025](adr/0025-overlays-and-handles.md)). Points,
  segments, lines, circles, rectangles, rotated rectangles, polygons and
  regions are drawn in their own frame; a transform or fixture is drawn as
  the axes of its `from` frame in its `to` frame. Handles: `point`;
  `start`/`end`; `center`/`radius`; `center`/`corner` (the corner keeps the
  centre and sets width and height in the rectangle's own axes); a rotated
  rectangle adds `rotate` (turns its x axis towards the handle and sets the
  width; the angle is written in degrees); polygons `v0`, `v1`, … and an
  insertion handle `e0`, `e1`, … in the middle of each edge (dragging
  `e<i>` inserts a vertex after `v<i>`). Every handle has a role
  (`HandleRole`: `center` and `point` move, `corner` and `radius`
  resize, `rotate` rotates, segment ends and polygon vertices are
  vertices, `e<i>` inserts).
  Drawing new values ([ADR 0030](adr/0030-geometry-creation.md)): a point
  is a click; a segment, circle (centre to edge), rectangle and rotated
  rectangle (corner to corner, angle 0) are drags; a polygon is 3 to
  10 000 clicks. Lines have no gesture.
- **Measurements.** Measurements say what they are: a distance or area in
  the units of a frame is a pixel quantity (`std.pixel_length` in `px`,
  `std.pixel_area` in `px2`), a physical one a `std.length` or `std.area`.
  There is deliberately no conversion between the two: the only way from
  pixels to millimetres is a `std.calibration` (`frame`, `pixel_size`, a
  positive length), and the physical nodes fail with `calibration-mismatch`
  when its frame is not the frame of the points, region or image measured.
  A calibration is square pixels of one size, without lens distortion or
  perspective; the result is in the unit of `pixel_size` (its square for
  areas). `std.measure.within_tolerance` returns `ok = false` for a value
  outside its tolerance, a rejected part, and fails only when it cannot
  decide (a failed input, `invalid-tolerance`), an invalid inspection.
