//! High-Hz (144+ FPS) skeletal animation evaluator with quaternion SLERP
//! and GoldSrc upper/lower body (`gaitsequence`) skeletal bone splitting.

use bevy::prelude::*;
use goldsrc_formats::ir::{BoneData, SequenceData};

use super::store::{SpawnedSkinnedModel, StudioModelStore};

/// Snapshot of the last skeletal pose committed to GPU vertex buffers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SkinnedPoseKey {
    pub sequence_index: usize,
    pub frame_progress: f32,
    pub gait_sequence_index: Option<usize>,
    pub gait_frame_progress: f32,
    pub blending: [u8; 2],
}

/// Component attached to entities playing a StudioModel skeletal animation.
#[derive(Component, Debug, Clone)]
pub struct StudioAnimatedModel {
    pub model_id: String,
    pub sequence_index: usize,
    pub frame_progress: f32,
    pub fps: f32,
    pub is_looping: bool,
    pub hold_at_end: bool,
    pub idle_sequence_index: usize,
    pub is_viewmodel: bool,
    pub last_event_frame: i32,
    /// Animation blend parameters (`[yaw_or_0, pitch]` in `0..=255`; `128` = neutral/level).
    pub blending: [u8; 2],
    /// Optional lower-body locomotion gait sequence (`pev->gaitsequence` parity).
    /// When `Some`, bones from pelvis down to legs use the gait sequence while bones from
    /// `Bip01 Spine` upward use `sequence_index`.
    pub gait_sequence_index: Option<usize>,
    pub gait_frame_progress: f32,
    pub gait_fps: f32,
    /// List of `(child_entity, submesh_index)` for bodygroup visibility control.
    pub mesh_entities: Vec<(Entity, usize)>,
    /// Axis-conversion parent node holding bone joint entities for GPU `SkinnedMesh`.
    pub skin_root: Option<Entity>,
    /// Joint entities indexed 1:1 with `model.rig.bones`.
    pub joint_entities: Vec<Entity>,
    /// Interpolated bone transforms evaluated during the current frame.
    pub current_bone_transforms: Vec<Mat4>,
    /// Previous sequence pose snapshot used for `0.2s` `StudioSlerpBones` cross-fade.
    pub prev_bone_transforms: Vec<Mat4>,
    /// Remaining duration (`0.0..=0.2s`) of cross-sequence bone SLERP blend.
    pub blend_timer: f32,
    /// Last pose state committed to GPU joint transforms (`None` before first skin pass).
    pub last_skinned_pose: Option<SkinnedPoseKey>,
}

impl StudioAnimatedModel {
    /// GoldSrc `StudioSetupBones` cross-sequence transition blend duration.
    pub const CROSSFADE_DURATION: f32 = 0.2;

    /// Creates a new animation controller for a given model.
    #[must_use]
    pub fn new(model_id: impl Into<String>, is_viewmodel: bool) -> Self {
        Self {
            model_id: model_id.into(),
            sequence_index: 0,
            frame_progress: 0.0,
            fps: 30.0,
            is_looping: true,
            hold_at_end: false,
            idle_sequence_index: 0,
            is_viewmodel,
            last_event_frame: -1,
            blending: [128, 128],
            gait_sequence_index: None,
            gait_frame_progress: 0.0,
            gait_fps: 30.0,
            mesh_entities: Vec::new(),
            skin_root: None,
            joint_entities: Vec::new(),
            current_bone_transforms: Vec::new(),
            prev_bone_transforms: Vec::new(),
            blend_timer: 0.0,
            last_skinned_pose: None,
        }
    }

    /// Assigns freshly spawned GPU-skinned submesh and joint entity handles.
    pub fn apply_spawned_skin(&mut self, spawned: SpawnedSkinnedModel) {
        self.mesh_entities = spawned.mesh_entities;
        self.skin_root = spawned.skin_root;
        self.joint_entities = spawned.joint_entities;
        self.last_skinned_pose = None;
    }

    /// Despawns current submesh and bone joint entities when swapping models.
    /// Underlying `Handle<Mesh>` assets remain shared and cached inside `StudioModelStore`.
    pub fn despawn_skinned_children(&mut self, commands: &mut Commands) {
        for (child_ent, _) in self.mesh_entities.drain(..) {
            commands.entity(child_ent).despawn_recursive();
        }
        if let Some(root) = self.skin_root.take() {
            commands.entity(root).despawn_recursive();
        }
        self.joint_entities.clear();
        self.last_skinned_pose = None;
    }

    fn snapshot_blend_transition(&mut self) {
        if !self.current_bone_transforms.is_empty() {
            self.prev_bone_transforms
                .clone_from(&self.current_bone_transforms);
            self.blend_timer = Self::CROSSFADE_DURATION;
        }
    }

    /// Sets the active primary sequence, resetting frame progress and updating FPS.
    pub fn set_sequence(&mut self, seq_idx: usize, fps: f32, looping: bool) {
        if self.sequence_index != seq_idx || !looping {
            if self.sequence_index != seq_idx {
                self.snapshot_blend_transition();
            }
            self.sequence_index = seq_idx;
            self.frame_progress = 0.0;
            self.fps = fps;
            self.is_looping = looping;
            self.hold_at_end = false;
            self.last_event_frame = -1;
        }
    }

    /// Sets a one-shot primary sequence that freezes on its last frame when finished
    /// (used for grenade pin-pull cocked pose while LMB is held).
    pub fn set_sequence_hold(&mut self, seq_idx: usize, fps: f32) {
        if self.sequence_index != seq_idx || !self.hold_at_end {
            if self.sequence_index != seq_idx {
                self.snapshot_blend_transition();
            }
            self.sequence_index = seq_idx;
            self.frame_progress = 0.0;
            self.fps = fps;
            self.is_looping = false;
            self.hold_at_end = true;
            self.last_event_frame = -1;
        }
    }

    /// Sets the lower-body gait locomotion sequence (`gaitsequence`) without resetting
    /// `gait_frame_progress` unless the sequence index actually changed.
    pub fn set_gait_sequence(&mut self, seq_idx: usize, fps: f32) {
        if self.gait_sequence_index != Some(seq_idx) {
            self.gait_sequence_index = Some(seq_idx);
            self.gait_frame_progress = 0.0;
        }
        self.gait_fps = fps;
    }
}

/// Interpolates a single bone `b` between `(f0, f1, alpha)` for a given blend slice.
#[inline]
fn eval_bone_at_frames(
    blend_frames: &[Vec<[f32; 16]>],
    f0: usize,
    f1: usize,
    alpha: f32,
    b: usize,
) -> (Quat, Vec3) {
    let m0 = Mat4::from_cols_array(&blend_frames[f0][b]);
    let m1 = Mat4::from_cols_array(&blend_frames[f1][b]);
    let (_s0, r0, t0) = m0.to_scale_rotation_translation();
    let (_s1, r1, t1) = m1.to_scale_rotation_translation();
    (r0.slerp(r1, alpha), t0.lerp(t1, alpha))
}

/// Samples SLERP-interpolated world bone matrices (supporting 9-way blend grids) into `out`.
fn sample_interpolated_bones(
    seq: &SequenceData,
    frame_progress: f32,
    looping: bool,
    blending: [u8; 2],
    out: &mut Vec<Mat4>,
) {
    out.clear();
    let num_frames = seq.bone_matrices.len();
    if num_frames == 0 {
        return;
    }

    let f0 = (frame_progress.floor() as usize).min(num_frames - 1);
    let f1 = if looping {
        (f0 + 1) % num_frames
    } else {
        (f0 + 1).min(num_frames - 1)
    };
    let alpha = (frame_progress - frame_progress.floor()).clamp(0.0, 1.0);

    // Full 9-way GoldSrc blend grid evaluation (e.g., player aim pitch rows 0..2)
    if seq.blend_count == 9
        && seq.blend_bone_matrices.len() == 9
        && seq.blend_bone_matrices.iter().all(|b| b.len() > f1)
    {
        let u = (f32::from(blending[0]) / 255.0) * 2.0;
        let v = (f32::from(blending[1]) / 255.0) * 2.0;
        let bx0 = (u.floor() as usize).min(1);
        let bx1 = bx0 + 1;
        let tx = (u - bx0 as f32).clamp(0.0, 1.0);
        let by0 = (v.floor() as usize).min(1);
        let by1 = by0 + 1;
        let ty = (v - by0 as f32).clamp(0.0, 1.0);

        let b00 = &seq.blend_bone_matrices[by0 * 3 + bx0];
        let b10 = &seq.blend_bone_matrices[by0 * 3 + bx1];
        let b01 = &seq.blend_bone_matrices[by1 * 3 + bx0];
        let b11 = &seq.blend_bone_matrices[by1 * 3 + bx1];

        let num_bones = b00[f0].len().min(b11[f1].len());
        out.reserve(num_bones);
        for b in 0..num_bones {
            let (r00, t00) = eval_bone_at_frames(b00, f0, f1, alpha, b);
            let (r10, t10) = eval_bone_at_frames(b10, f0, f1, alpha, b);
            let (r01, t01) = eval_bone_at_frames(b01, f0, f1, alpha, b);
            let (r11, t11) = eval_bone_at_frames(b11, f0, f1, alpha, b);

            let r_top = r00.slerp(r10, tx);
            let t_top = t00.lerp(t10, tx);
            let r_bot = r01.slerp(r11, tx);
            let t_bot = t01.lerp(t11, tx);

            let rot = r_top.slerp(r_bot, ty);
            let trans = t_top.lerp(t_bot, ty);
            out.push(Mat4::from_rotation_translation(rot, trans));
        }
        return;
    }

    let m0_slice = &seq.bone_matrices[f0];
    let m1_slice = &seq.bone_matrices[f1];
    let num_bones = m0_slice.len().min(m1_slice.len());

    out.reserve(num_bones);
    for b in 0..num_bones {
        let mat0 = Mat4::from_cols_array(&m0_slice[b]);
        let mat1 = Mat4::from_cols_array(&m1_slice[b]);

        let (_s0, r0, t0) = mat0.to_scale_rotation_translation();
        let (_s1, r1, t1) = mat1.to_scale_rotation_translation();

        let rot = r0.slerp(r1, alpha);
        let trans = t0.lerp(t1, alpha);
        out.push(Mat4::from_rotation_translation(rot, trans));
    }
}

fn is_gait_lower_bone(bones: &[BoneData], idx: usize) -> bool {
    let name = &bones[idx].name;
    if name.eq_ignore_ascii_case("Bip01") || name.eq_ignore_ascii_case("Bip01 Pelvis") {
        return true;
    }
    // Walk ancestors up the tree; lower-body leg chain passes through Thigh/Calf/Foot/Toe
    // and excludes Bip01 Spine, torso, arms, head, and root props such as `Object04`.
    let mut cur = Some(idx);
    for _ in 0..bones.len() {
        let Some(c) = cur else {
            break;
        };
        let bname = &bones[c].name;
        if bname.eq_ignore_ascii_case("Bip01 Spine") {
            return false;
        }
        if bname.contains("Thigh")
            || bname.contains("Calf")
            || bname.contains("Foot")
            || bname.contains("Toe")
        {
            return true;
        }
        cur = usize::try_from(bones[c].parent_index)
            .ok()
            .filter(|&p| p < bones.len());
    }
    false
}

/// Merges lower-body gait bones (`Bip01` + `Bip01 Pelvis` + legs) with upper-body primary sequence bones
/// (`Bip01 Spine` + torso + arms + head + `Object*`), matching `GameStudioModelRenderer.cpp:355-368`.
fn merge_gait_and_upper_bones(bones: &[BoneData], upper: &mut [Mat4], gait: &[Mat4]) {
    let count = bones.len().min(upper.len()).min(gait.len());
    if count == 0 {
        return;
    }

    let pelvis_idx = bones
        .iter()
        .position(|b| b.name.eq_ignore_ascii_case("Bip01 Pelvis"))
        .unwrap_or(0);

    let has_spine = bones
        .iter()
        .any(|b| b.name.eq_ignore_ascii_case("Bip01 Spine"));
    if !has_spine {
        return;
    }

    let gait_pelvis_pos = gait[pelvis_idx].w_axis.truncate();
    let upper_pelvis_pos = upper[pelvis_idx].w_axis.truncate();
    let pelvis_translation_delta = Vec4::from((gait_pelvis_pos - upper_pelvis_pos, 0.0));

    for i in 0..count {
        if is_gait_lower_bone(bones, i) {
            upper[i] = gait[i];
        } else {
            upper[i].w_axis += pelvis_translation_delta;
        }
    }
}

/// Applies GoldSrc `StudioSlerpBones` cross-sequence fade from `prev` into `cur`.
fn apply_crossfade_slerp(prev: &[Mat4], cur: &mut [Mat4], alpha: f32) {
    let t = alpha.clamp(0.0, 1.0);
    for (p_mat, c_mat) in prev.iter().zip(cur.iter_mut()) {
        let (_s0, r0, t0) = p_mat.to_scale_rotation_translation();
        let (_s1, r1, t1) = c_mat.to_scale_rotation_translation();
        *c_mat = Mat4::from_rotation_translation(r0.slerp(r1, t), t0.lerp(t1, t));
    }
}

/// Evaluates skeletal bone poses at sub-frame precision and updates GPU skinning joint transforms.
///
/// Uses reusable `Local` scratch buffers (0 per-frame heap allocations), `silicon_kit::CpuCaps`
/// hardware capability detection, and `ComputeTaskPool` parallelization when `>= 8` animated
/// entities require bone evaluation in the same frame.
#[derive(Default)]
pub struct StudioAnimScratch {
    cpu_caps: Option<silicon_kit::CpuCaps>,
    interp_bones: Vec<Mat4>,
    gait_bones: Vec<Mat4>,
    id_buf: String,
    parallel_jobs: Vec<ParallelAnimJob>,
}

struct ParallelAnimJob {
    model_idx: usize,
    entity: Entity,
    sequence_index: usize,
    frame_progress: f32,
    is_looping: bool,
    blending: [u8; 2],
    gait_sequence_index: Option<usize>,
    gait_frame_progress: f32,
    blend_timer: f32,
    prev_bones: Vec<Mat4>,
    out_bones: Vec<Mat4>,
    gait_scratch: Vec<Mat4>,
}

#[allow(clippy::too_many_arguments)]
fn evaluate_pose_into(
    seq: &SequenceData,
    gait_seq: Option<&SequenceData>,
    bones_rig: &[BoneData],
    frame_progress: f32,
    is_looping: bool,
    blending: [u8; 2],
    gait_frame_progress: f32,
    blend_timer: f32,
    prev_bones: &[Mat4],
    dt: f32,
    interp_bones: &mut Vec<Mat4>,
    gait_bones: &mut Vec<Mat4>,
) -> f32 {
    sample_interpolated_bones(seq, frame_progress, is_looping, blending, interp_bones);

    let mut next_blend_timer = blend_timer;
    if blend_timer > 0.0 && prev_bones.len() == interp_bones.len() {
        let blend_alpha =
            1.0 - (blend_timer / StudioAnimatedModel::CROSSFADE_DURATION).clamp(0.0, 1.0);
        apply_crossfade_slerp(prev_bones, interp_bones, blend_alpha);
        next_blend_timer = (blend_timer - dt).max(0.0);
    } else if blend_timer > 0.0 {
        next_blend_timer = 0.0;
    }

    if let Some(g_seq) = gait_seq
        && !g_seq.bone_matrices.is_empty()
    {
        sample_interpolated_bones(
            g_seq,
            gait_frame_progress,
            (g_seq.flags & 1) != 0,
            [128, 128],
            gait_bones,
        );
        merge_gait_and_upper_bones(bones_rig, interp_bones, gait_bones);
    }

    next_blend_timer
}

fn lookup_model_zero_alloc<'a>(
    store: &'a StudioModelStore,
    model_id: &str,
    id_buf: &mut String,
) -> Option<&'a super::store::StudioModelData> {
    if let Some(found) = store.models.get(model_id) {
        return Some(found.as_ref());
    }
    id_buf.clear();
    id_buf.reserve(model_id.len());
    for ch in model_id.chars() {
        if ch == '\\' {
            id_buf.push('/');
        } else {
            id_buf.push(ch.to_ascii_lowercase());
        }
    }
    store
        .models
        .get(id_buf.as_str())
        .map(std::sync::Arc::as_ref)
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub fn studio_animation_system(
    mut commands: Commands,
    time: Res<Time>,
    model_store: Res<StudioModelStore>,
    search_paths: Option<Res<crate::audio::GameSearchPaths>>,
    mut audio_bank: Option<ResMut<crate::audio::GoldSrcAudioBank>>,
    mut audio_sources: Option<ResMut<Assets<AudioSource>>>,
    mut query: Query<(
        Entity,
        &mut StudioAnimatedModel,
        Option<&Visibility>,
        Option<&InheritedVisibility>,
    )>,
    mut joint_transforms: Query<&mut Transform>,
    mut scratch: Local<StudioAnimScratch>,
) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }

    if scratch.cpu_caps.is_none() {
        let caps = silicon_kit::CpuCaps::detect();
        tracing::debug!(
            avx2 = caps.has_avx2(),
            f16c = caps.has_f16c(),
            sse42 = caps.has_sse42(),
            "Initialized StudioAnimScratch CPU capabilities"
        );
        scratch.cpu_caps = Some(caps);
    }
    if scratch.interp_bones.capacity() < 64 {
        scratch.interp_bones.reserve(64);
    }
    if scratch.gait_bones.capacity() < 64 {
        scratch.gait_bones.reserve(64);
    }

    let mut active_eval_count = 0usize;
    for (_, _anim, vis_opt, inherited_vis_opt) in &query {
        let is_hidden = vis_opt.is_some_and(|v| *v == Visibility::Hidden)
            || inherited_vis_opt.is_some_and(|iv| !iv.get());
        if !is_hidden {
            active_eval_count += 1;
        }
    }

    let use_parallel = active_eval_count >= 8;
    let mut job_cursor = 0usize;

    let StudioAnimScratch {
        interp_bones,
        gait_bones,
        id_buf,
        parallel_jobs,
        ..
    } = &mut *scratch;

    for (entity, mut anim, vis_opt, inherited_vis_opt) in &mut query {
        let is_hidden = vis_opt.is_some_and(|v| *v == Visibility::Hidden)
            || inherited_vis_opt.is_some_and(|iv| !iv.get());
        let Some(model_data) = lookup_model_zero_alloc(&model_store, &anim.model_id, id_buf) else {
            continue;
        };

        let sequences = &model_data.model.rig.sequences;
        if anim.sequence_index >= sequences.len() {
            continue;
        }

        let seq = &sequences[anim.sequence_index];
        let num_frames = seq.bone_matrices.len();
        if num_frames == 0 {
            continue;
        }

        // 1. Advance primary frame time
        anim.frame_progress += dt * anim.fps;

        let total_f = num_frames as f32;
        if anim.is_looping {
            if anim.frame_progress >= total_f {
                anim.last_event_frame = -1;
            }
            anim.frame_progress = anim.frame_progress.rem_euclid(total_f);
        } else if anim.frame_progress >= (total_f - 1.0).max(0.0) {
            anim.frame_progress = (total_f - 1.0).max(0.0);
            if anim.is_viewmodel
                && !anim.hold_at_end
                && anim.sequence_index != anim.idle_sequence_index
            {
                let target_idle = anim.idle_sequence_index;
                let idle_fps = sequences.get(target_idle).map_or(30.0, |s| s.fps);
                anim.set_sequence(target_idle, idle_fps, true);
                continue;
            }
        }

        // Advance gait sequence time if configured (for 3rd-person player models)
        if let Some(gait_idx) = anim.gait_sequence_index
            && let Some(gait_seq) = sequences.get(gait_idx)
            && !gait_seq.bone_matrices.is_empty()
        {
            anim.gait_frame_progress += dt * anim.gait_fps;
            let gait_total = gait_seq.bone_matrices.len() as f32;
            if (gait_seq.flags & 1) != 0 {
                anim.gait_frame_progress = anim.gait_frame_progress.rem_euclid(gait_total);
            } else {
                anim.gait_frame_progress =
                    anim.gait_frame_progress.min((gait_total - 1.0).max(0.0));
            }
        }

        // 2. Dispatch sequence audio events (mstudioevent_t 5004 sound playback)
        let cur_frame_i32 = anim.frame_progress.floor() as i32;
        if cur_frame_i32 != anim.last_event_frame {
            for ev in &seq.events {
                if ev.frame > anim.last_event_frame
                    && ev.frame <= cur_frame_i32
                    && !ev.options.is_empty()
                    && (std::path::Path::new(&ev.options)
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("wav"))
                        || ev.options.contains('/'))
                    && let (Some(paths), Some(ref mut bank), Some(ref mut sources)) = (
                        search_paths.as_ref(),
                        audio_bank.as_mut(),
                        audio_sources.as_mut(),
                    )
                    && let Some(h) = bank.get_or_load_sound(&ev.options, &paths.dirs, sources)
                {
                    commands.spawn((AudioPlayer::new(h), PlaybackSettings::DESPAWN));
                }
            }
            anim.last_event_frame = cur_frame_i32;
        }

        // 3. Skip GPU mesh mutation when hidden or frozen at an identical pose
        let pose_unchanged = anim.blend_timer <= 0.0
            && anim.last_skinned_pose.is_some_and(|prev| {
                prev.sequence_index == anim.sequence_index
                    && (prev.frame_progress - anim.frame_progress).abs() < 1e-4
                    && prev.gait_sequence_index == anim.gait_sequence_index
                    && prev.blending == anim.blending
                    && (anim.gait_sequence_index.is_none()
                        || (prev.gait_frame_progress - anim.gait_frame_progress).abs() < 1e-4)
            });
        if is_hidden || pose_unchanged {
            if anim.blend_timer > 0.0 {
                anim.blend_timer = (anim.blend_timer - dt).max(0.0);
            }
            continue;
        }

        if use_parallel {
            if job_cursor >= parallel_jobs.len() {
                parallel_jobs.push(ParallelAnimJob {
                    model_idx: 0,
                    entity,
                    sequence_index: anim.sequence_index,
                    frame_progress: anim.frame_progress,
                    is_looping: anim.is_looping,
                    blending: anim.blending,
                    gait_sequence_index: anim.gait_sequence_index,
                    gait_frame_progress: anim.gait_frame_progress,
                    blend_timer: anim.blend_timer,
                    prev_bones: Vec::with_capacity(64),
                    out_bones: Vec::with_capacity(64),
                    gait_scratch: Vec::with_capacity(64),
                });
            }
            let job = &mut parallel_jobs[job_cursor];
            job.entity = entity;
            job.sequence_index = anim.sequence_index;
            job.frame_progress = anim.frame_progress;
            job.is_looping = anim.is_looping;
            job.blending = anim.blending;
            job.gait_sequence_index = anim.gait_sequence_index;
            job.gait_frame_progress = anim.gait_frame_progress;
            job.blend_timer = anim.blend_timer;
            job.prev_bones.clear();
            if anim.blend_timer > 0.0 {
                job.prev_bones.extend_from_slice(&anim.prev_bone_transforms);
            }
            job.model_idx = job_cursor;
            job_cursor += 1;
        } else {
            let gait_seq = anim
                .gait_sequence_index
                .and_then(|g_idx| sequences.get(g_idx));
            let next_timer = evaluate_pose_into(
                seq,
                gait_seq,
                &model_data.model.rig.bones,
                anim.frame_progress,
                anim.is_looping,
                anim.blending,
                anim.gait_frame_progress,
                anim.blend_timer,
                &anim.prev_bone_transforms,
                dt,
                interp_bones,
                gait_bones,
            );
            anim.blend_timer = next_timer;
            anim.current_bone_transforms.clone_from(interp_bones);
            anim.last_skinned_pose = Some(SkinnedPoseKey {
                sequence_index: anim.sequence_index,
                frame_progress: anim.frame_progress,
                gait_sequence_index: anim.gait_sequence_index,
                gait_frame_progress: anim.gait_frame_progress,
                blending: anim.blending,
            });

            for (&joint_entity, bm) in anim.joint_entities.iter().zip(interp_bones.iter()) {
                if let Ok(mut tf) = joint_transforms.get_mut(joint_entity) {
                    let (_, rot, trans) = bm.to_scale_rotation_translation();
                    *tf = Transform::from_rotation(rot).with_translation(trans);
                }
            }
        }
    }

    if use_parallel && job_cursor > 0 {
        let jobs_slice = &mut parallel_jobs[..job_cursor];
        let store_ref = &*model_store;
        // Resolve model pointers? Instead, look up by entity's anim.model_id on main thread or pass model_id.
        // We can evaluate in parallel via ComputeTaskPool::get().scope:
        let pool = bevy::tasks::ComputeTaskPool::get();
        let chunk_size = (jobs_slice.len() / pool.thread_num().max(1)).max(1);
        let q_readonly = &query;
        pool.scope(|s| {
            for chunk in jobs_slice.chunks_mut(chunk_size) {
                s.spawn(async move {
                    let mut local_id = String::with_capacity(64);
                    for job in chunk {
                        let Ok((_, anim_ref, _, _)) = q_readonly.get(job.entity) else {
                            continue;
                        };
                        let Some(model_data) =
                            lookup_model_zero_alloc(store_ref, &anim_ref.model_id, &mut local_id)
                        else {
                            continue;
                        };
                        let sequences = &model_data.model.rig.sequences;
                        let Some(seq) = sequences.get(job.sequence_index) else {
                            continue;
                        };
                        let gait_seq = job
                            .gait_sequence_index
                            .and_then(|g_idx| sequences.get(g_idx));
                        job.blend_timer = evaluate_pose_into(
                            seq,
                            gait_seq,
                            &model_data.model.rig.bones,
                            job.frame_progress,
                            job.is_looping,
                            job.blending,
                            job.gait_frame_progress,
                            job.blend_timer,
                            &job.prev_bones,
                            dt,
                            &mut job.out_bones,
                            &mut job.gait_scratch,
                        );
                    }
                });
            }
        });

        for job in jobs_slice {
            if let Ok((_, mut anim, _, _)) = query.get_mut(job.entity) {
                anim.blend_timer = job.blend_timer;
                anim.current_bone_transforms.clone_from(&job.out_bones);
                anim.last_skinned_pose = Some(SkinnedPoseKey {
                    sequence_index: anim.sequence_index,
                    frame_progress: anim.frame_progress,
                    gait_sequence_index: anim.gait_sequence_index,
                    gait_frame_progress: anim.gait_frame_progress,
                    blending: anim.blending,
                });
                for (&joint_entity, bm) in anim.joint_entities.iter().zip(job.out_bones.iter()) {
                    if let Ok(mut tf) = joint_transforms.get_mut(joint_entity) {
                        let (_, rot, trans) = bm.to_scale_rotation_translation();
                        *tf = Transform::from_rotation(rot).with_translation(trans);
                    }
                }
            }
        }
    }
}
