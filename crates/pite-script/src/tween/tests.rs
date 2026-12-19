// SPDX-License-Identifier: MIT OR Apache-2.0
//! Unit tests for tween interpolation, easing curves, and Python API controls.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use pite_core::NodeTree;

use super::curve::{eval_curve, EaseType, TransType, TweenValue};
use super::step::TweenStep;
use super::*;

#[test]
fn curve_endpoints_and_easings_are_bounded() {
    for trans in [
        TransType::Linear,
        TransType::Quad,
        TransType::Cubic,
        TransType::Sine,
        TransType::Back,
        TransType::Bounce,
        TransType::Elastic,
    ] {
        for ease in [
            EaseType::In,
            EaseType::Out,
            EaseType::InOut,
            EaseType::OutIn,
        ] {
            assert!((eval_curve(trans, ease, 0.0) - 0.0).abs() < 1e-6);
            assert!((eval_curve(trans, ease, 1.0) - 1.0).abs() < 1e-6);
        }
    }
}

#[test]
fn tween_interpolates_vec2_color_and_cleans_up() {
    let _guard = crate::host::HOST_SERIAL.lock().unwrap();
    crate::ensure_python_init();
    tween_clear();

    let mut tree = pite_core::NodeTree::new();
    let mut props = pite_core::Props::default();
    props.insert("position", pite_core::PropValue::Vec2(0.0, 0.0));
    props.insert("modulate", pite_core::PropValue::Color(0, 0, 0, 255));
    tree.insert(pite_core::NodeDesc {
        id: NodeId::from("box"),
        name: "box".into(),
        type_name: "Sprite2D".into(),
        parent: None,
        props,
        script: None,
    })
    .unwrap();
    let host = Arc::new(ScriptHost::new(tree));

    let tw = create_tween();
    {
        let mut reg = lock_tweens();
        let entry = reg.entry_mut(tw.id).unwrap();
        entry.push_step(TweenStep::property(
            NodeId::from("box"),
            "position".into(),
            TweenValue::Vec2(100.0, 200.0),
            1.0,
        ));
        entry.next_parallel = true;
        entry.push_step(TweenStep::property(
            NodeId::from("box"),
            "modulate".into(),
            TweenValue::Color(200, 100, 50, 255),
            1.0,
        ));
    }

    assert!(tw.is_running());
    // NaN and negative deltas are ignored without poisoning elapsed time.
    assert!(tween_tick(&host, f64::NAN).is_empty());
    assert!(tween_tick(&host, -1.0).is_empty());
    assert!(tween_tick(&host, 0.5).is_empty());
    assert_eq!(host.get_vec2("box", "position").x, 50.0);
    assert_eq!(host.get_vec2("box", "position").y, 100.0);

    assert!(tween_tick(&host, 0.5).is_empty());
    assert_eq!(host.get_vec2("box", "position").x, 100.0);
    assert!(!tw.is_running());
    tween_clear();
}

#[test]
fn tween_python_api_covers_curves_loops_and_playback_controls() {
    let _guard = crate::host::HOST_SERIAL.lock().unwrap();
    crate::ensure_python_init();
    tween_clear();

    let mut tree = pite_core::NodeTree::new();
    let mut props = pite_core::Props::default();
    props.insert("position", pite_core::PropValue::Vec2(0.0, 0.0));
    props.insert("rotation", pite_core::PropValue::Num(0.0));
    tree.insert(pite_core::NodeDesc {
        id: NodeId::from("actor"),
        name: "actor".into(),
        type_name: "Node2D".into(),
        parent: None,
        props,
        script: None,
    })
    .unwrap();
    let host = Arc::new(ScriptHost::new(tree));

    let hits = Python::attach(|py| {
        let pite_mod = py.import("pite").unwrap();
        let ns = pyo3::types::PyDict::new(py);
        ns.set_item("pite", pite_mod).unwrap();
        py.run(
            pyo3::ffi::c_str!(
                r#"
actor = pite.Node2D()
actor.node_path = "actor"
events = []
t = pite.tween()
t.property(actor, "rotation", 10.0, 0.4).from_(0.0).delay(0.1).ease("in_out").trans("back")
t.parallel().property(actor, "position", (20.0, 40.0), 0.4).ease("out_in").trans("bounce")
t.interval(0.1)
t.callback(lambda: events.append("cb"))
t.loops(2)
t.on_finished(lambda: events.append("done"))

assert t.is_running()
t.pause()
assert not t.is_running()
t.play()
assert t.is_running()

t2 = pite.tween()
t2.property(actor, "rotation", 99.0, 1.0).trans("elastic")
t2.stop()
assert not t2.is_running()

t3 = pite.tween()
t3.property(actor, "rotation", 50.0, 1.0).trans("sine")
t3.kill()
assert not t3.is_running()
"#
            ),
            Some(&ns),
            Some(&ns),
        )
        .unwrap();
        ns.get_item("events").unwrap().unwrap().unbind()
    });

    // Tick through 2 loops (each ~0.6s)
    for _ in 0..15 {
        let errs = tween_tick(&host, 0.1);
        assert!(errs.is_empty(), "tween errors: {errs:?}");
    }
    Python::attach(|py| {
        let list: Vec<String> = hits.extract(py).unwrap();
        assert_eq!(list.iter().filter(|s| *s == "cb").count(), 2);
        assert_eq!(list.iter().filter(|s| *s == "done").count(), 1);
    });

    // Exercise remaining EaseType/TransType combinations
    for trans in [
        TransType::Linear,
        TransType::Quad,
        TransType::Cubic,
        TransType::Sine,
        TransType::Back,
        TransType::Bounce,
        TransType::Elastic,
    ] {
        for ease in [
            EaseType::In,
            EaseType::Out,
            EaseType::InOut,
            EaseType::OutIn,
        ] {
            let v = eval_curve(trans, ease, 0.5);
            assert!(v.is_finite());
        }
    }
    tween_clear();
}

#[test]
fn empty_tween_survives_tick_until_steps_added() {
    let _guard = crate::host::HOST_SERIAL.lock().unwrap();
    crate::ensure_python_init();
    tween_clear();

    let host = Arc::new(ScriptHost::new(NodeTree::new()));
    let tw = create_tween();

    assert!(tween_tick(&host, 0.016).is_empty());
    assert!(lock_tweens()
        .tweens
        .iter()
        .any(|t| t.id == tw.id && !t.killed));

    let called = Arc::new(AtomicBool::new(false));
    let called_clone = called.clone();
    let cb: Py<PyAny> = Python::attach(|py| {
        pyo3::types::PyCFunction::new_closure(
            py,
            None,
            None,
            move |_args: &Bound<'_, pyo3::types::PyTuple>,
                  _kwargs: Option<&Bound<'_, pyo3::types::PyDict>>| {
                called_clone.store(true, Ordering::SeqCst);
            },
        )
        .unwrap()
        .into_any()
        .unbind()
    });
    {
        let mut reg = lock_tweens();
        let entry = reg.entry_mut(tw.id).unwrap();
        entry.push_step(TweenStep::callback(Arc::new(cb), 0.0));
    }

    assert!(tween_tick(&host, 0.016).is_empty());
    assert!(called.load(Ordering::SeqCst));
    assert!(lock_tweens().tweens.is_empty());
}
