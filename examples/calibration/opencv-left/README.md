# Thirteen photographs of a checkerboard

`left01.jpg` to `left09.jpg` and `left11.jpg` to `left14.jpg` are unchanged
copies from the directory `samples/data` of OpenCV 4.14.0
(<https://github.com/opencv/opencv>), distributed under the Apache License 2.0
(`LICENSE`, copied from the same release). There is no `left10.jpg` there.

| | |
| --- | --- |
| Pictures | 640 × 480, 8 bits, JPEG, the left camera of a stereo pair |
| Target | checkerboard, 9 × 6 inner corners |
| Square | 25 mm, from `square_size` in OpenCV's `left_intrinsics.yml` |
| Camera, lens, date, conditions | not recorded |
| Uncertainty of the target | not recorded; nothing here is traceable |
| Reference calibration | `left_intrinsics.yml` in the same directory: f = 535.92 px (one focal length), principal point (342.28, 235.57) in OpenCV's convention, mean reprojection error 0.393 px |

The size of the squares scales the poses and nothing else: focal lengths, the
principal point and the distortion do not depend on it.
