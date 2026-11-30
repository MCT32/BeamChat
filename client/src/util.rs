use crate::packet::Camera;

pub fn position_to_camera_space(camera: &Camera, position: glam::Vec3) -> glam::Vec3 {
    camera.rotation * (position - camera.position)
}

// TODO: Support other types
// TODO: Error for mismatched size
// TODO: Consider returning output instead of writing to it
pub fn stereo_frames_to_interleaved(input: &[(f32, f32)], output: &mut [f32]) {
    for (dst, &(left, right)) in output
        .chunks_exact_mut(2)
        .zip(input.iter()) {
            dst[0] = left;
            dst[1] = right;
        }
}

pub fn write_silence<T: cpal::Sample>(data: &mut [T], _: &cpal::OutputCallbackInfo) {
    for sample in data.iter_mut() {
        *sample = cpal::Sample::EQUILIBRIUM;
    }
}

// TODO: Support other types
// FIXME: Assumes stereo
pub fn write_noise(data: &mut Vec<f32>) {
    for sample in data.iter_mut() {
        *sample = rand::random_range(-1.0..1.0);
    }
}