//! What is kept to draw quicker keeps within what the device has free: a big project opened on a
//! phone with 3.6 GB of memory and 945 MB of it free asked the GPU and the processor for some
//! 1.6 GB together, and the system ended the app.

use crate::MemoryFacts;

const MB: u64 = 1 << 20;

/// The device a big project was opened on: its memory, what was free as it opened, the app's share.
fn phone() -> MemoryFacts {
    MemoryFacts { total: Some(3642 * MB), available: Some(945 * MB), app: Some(512 * MB) }
}

/// All the budgets as the session hands them out.
fn handed_out(m: &MemoryFacts) -> u64 {
    let gpu = m.gpu_budgets();
    gpu.layers
        + gpu.composite
        + gpu.nested
        + m.gpu_frames_budget()
        + m.processor_frames_budget()
        + m.pictures_budget()
        + m.undo_budget()
        + m.effects_budget()
        // (no limit where the system doesn't say what is free: the setting's usual level then)
        + m.video_fit().min(crate::video::DEFAULT_BUDGET) as u64
}

/// The 8 GB tablet the system ended the app on, as it started: 3.4 GB free.
fn tablet() -> MemoryFacts {
    MemoryFacts { total: Some(7686 * MB), available: Some(3400 * MB), app: Some(512 * MB) }
}

#[test]
fn the_undo_effects_and_video_pictures_keep_within_what_is_free_too() {
    // as made from the tablet's whole memory: undo 960 MB, effects 480 MB, video pictures 512 MB
    // (1.9 GB) beside the others' 3.5 GB, of 3.4 GB free
    let m = tablet();
    let unfitted = MemoryFacts { available: None, ..m };
    assert_eq!(
        (unfitted.undo_budget() / MB, unfitted.effects_budget() / MB, crate::video::DEFAULT_BUDGET as u64 / MB),
        (960, 480, 512)
    );
    assert_eq!(unfitted.video_fit(), usize::MAX);
    assert!(m.whole_budgets_sum() > 5000 * MB, "{} MB", m.whole_budgets_sum() / MB);
    // handed out: all of them within half of what is free
    let all = handed_out(&m);
    assert!(all <= 1700 * MB, "the budgets take {} MB of 3400 MB free", all / MB);
    assert!(m.undo_budget() <= 320 * MB && m.undo_budget() >= 128 * MB, "undo {} MB", m.undo_budget() / MB);
    assert!(m.effects_budget() <= 160 * MB, "effects {} MB", m.effects_budget() / MB);
    assert!(
        m.video_fit() as u64 <= 170 * MB && m.video_fit() as u64 >= 64 * MB,
        "video {} MB",
        m.video_fit() as u64 / MB
    );
    // and a 2.9 GB phone with 1 GB free (the system ended the app in front on one): 512 MB in all
    let phone = MemoryFacts { total: Some(2900 * MB), available: Some(1024 * MB), app: Some(256 * MB) };
    assert!(handed_out(&phone) <= 512 * MB, "{} MB", handed_out(&phone) / MB);
    assert!(phone.gpu_budgets().layers <= 128 * MB, "{} MB", phone.gpu_budgets().layers / MB);
}

#[test]
fn a_big_projects_budgets_keep_within_half_of_what_is_free() {
    let m = phone();
    // as made from the whole memory they are far more than is free
    assert!(m.whole_budgets_sum() > 945 * MB, "{} MB", m.whole_budgets_sum() / MB);
    let all = handed_out(&m);
    assert!(all <= 945 * MB / 2, "the budgets take {} MB of 945 MB free", all / MB);
    // and still enough to draw a 1920×1080 frame's layers and its composite
    let gpu = m.gpu_budgets();
    assert!(gpu.layers >= 100 * MB && gpu.composite >= 32 * MB, "{gpu:?}");
    assert!(gpu.unshown <= gpu.layers / 4);
}

#[test]
fn a_device_with_room_keeps_its_budgets_whole() {
    let roomy = MemoryFacts { total: Some(24 << 30), available: Some(23 << 30), app: Some(512 * MB) };
    assert_eq!(roomy.gpu_budgets(), tooncraft_gpu::budgets_for(roomy.total, roomy.available));
    assert_eq!(handed_out(&roomy), roomy.whole_budgets_sum());
    // nothing said of what is free: nothing cut
    let unknown = MemoryFacts { total: Some(3642 * MB), available: None, app: None };
    assert_eq!(handed_out(&unknown), unknown.whole_budgets_sum());
}

#[test]
fn less_free_memory_cuts_every_budget_alike() {
    let less = MemoryFacts { available: Some(400 * MB), ..phone() };
    let more = phone();
    assert!(handed_out(&less) <= 200 * MB);
    assert!(less.gpu_budgets().layers < more.gpu_budgets().layers);
    assert!(less.pictures_budget() < more.pictures_budget());
    assert!(less.processor_frames_budget() < more.processor_frames_budget());
}
