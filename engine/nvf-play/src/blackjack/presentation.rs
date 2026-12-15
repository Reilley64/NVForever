//! Solo table camera intent. No player, world camera or game input is changed here.
//! Toggle POV switches views; the right stick (IJKL) looks around, and holding Down or Up
//! inspects the player's or dealer's cards, even while they are being dealt.

use super::{BlackjackAid, BlackjackInput, BlackjackScreen, BlackjackView};
use crate::bindings::{Bindings, Control, ControlInput, InputDevice};
use crate::pad::{self, PadInput};
use crate::pause::Paused;
use crate::tweaks::TweakSettings;
use bevy::prelude::*;

#[derive(Resource, Default, Clone, Copy, Debug, PartialEq)]
pub struct Presentation {
    pub enabled: bool,
    pub third_person: bool,
    /// Stick displacement in screen space, positive right and up.
    pub look: Vec2,
    /// -1 my cards, 0 normal, 1 dealer's cards.
    pub focus: i8,
    /// Last successful table action and its start in AidTime seconds.
    pub gesture: Option<(f32, BlackjackInput)>,
}

#[allow(clippy::too_many_arguments)]
impl super::Session {
    /// Only the presentation cue moves: cards take longer to land than the gap
    /// between deals. Neither the hand's settlement nor input timing changes.
    pub(super) fn align_payment(&mut self) {
        if let Some((at, _)) = &mut self.paid {
            for c in &self.shown {
                *at = at.max(c.since + super::CARD_SECONDS);
            }
            if let Some(flip) = self.reveal {
                *at = at.max(flip + super::REVEAL_SECONDS);
            }
        }
    }
}

// Gameplay shares F with Hit. Use the normal mouse alternative instead; a
// custom pad binding that would also play a card yields to the menu, too.
fn use_pov(b: &Bindings) -> bool {
    matches!(b.pad(Control::TogglePov), Some(PadInput::Button(button))
        if !pad::menu_buttons(pad::at_menu(fnv_game::blackjack::MENU_CODE)).iter().any(|&(p, _)| p == button)
        && !matches!(button, GamepadButton::DPadUp | GamepadButton::DPadDown | GamepadButton::Start | GamepadButton::Select))
}

fn mouse(b: &Bindings) -> MouseButton {
    b.get(Control::TogglePov).mouse.filter(|m| *m != MouseButton::Left).unwrap_or(MouseButton::Middle)
}

pub(super) fn camera_hint(b: &Bindings) -> String {
    let name = if b.device != InputDevice::Controller {
        crate::bindings::mouse_name(mouse(b))
    } else if use_pov(b) {
        b.pad_shown_of(Control::TogglePov)
    } else {
        pad::pad_shown(PadInput::Button(GamepadButton::LeftTrigger)).to_string()
    };
    format!("[{name}]")
}

fn switch_pressed(input: &ControlInput) -> bool {
    if input.suppressed() {
        false
    } else if !input.controller() {
        input.mouse.just_pressed(mouse(&input.bindings))
    } else if use_pov(&input.bindings) {
        input.pad_just_pressed(Control::TogglePov)
    } else {
        input.pads.iter().any(|g| g.just_pressed(GamepadButton::LeftTrigger))
    }
}

pub(super) fn update(
    mut view: ResMut<Presentation>,
    screen: Res<BlackjackScreen>,
    table: Option<Res<BlackjackView>>,
    tweaks: Option<Res<TweakSettings>>,
    mut aid: Option<ResMut<BlackjackAid>>,
    paused: Option<Res<Paused>>,
    input: Option<ControlInput>,
) {
    // A script can open standalone blackjack far from any casino. The renderer
    // can also fall back to a separate picture if it can't fit a placed table.
    let seated = tweaks.is_some_and(|t| t.immersive_blackjack) && table.is_none_or(|v| v.image.is_none());
    let Some(s) = screen.0.as_ref().filter(|s| seated && s.table_ref.is_some() && s.coop.is_none()) else {
        if view.enabled {
            *view = Presentation::default();
        }
        if let Some(mut a) = aid.filter(|a| a.camera.is_some() || a.focus != 0) {
            a.camera = None;
            a.focus = 0;
        }
        return;
    };
    let previous = (view.enabled, view.third_person, view.focus);
    view.enabled = true;
    if let Some(third) = aid.as_deref_mut().and_then(|a| a.camera.take()) {
        view.third_person = third;
    }
    if s.leaving.is_none() && s.help.is_none() && !paused.is_some_and(|p| p.0) {
        let held = |k| i8::from(input.as_ref().is_some_and(|i| i.keys.pressed(k)));
        if input.as_ref().is_some_and(switch_pressed) {
            view.third_person = !view.third_person;
        }
        view.focus = match held(KeyCode::ArrowUp) - held(KeyCode::ArrowDown) {
            0 => aid.as_ref().map_or(0, |a| a.focus),
            focus => focus,
        };
        view.look = if let Some(i) = input.as_ref().filter(|i| i.controller()) {
            pad::stick(&i.pads, false)
        } else {
            Vec2::new(f32::from(held(KeyCode::KeyL) - held(KeyCode::KeyJ)), f32::from(held(KeyCode::KeyI) - held(KeyCode::KeyK))).clamp_length_max(1.0)
        };
    }
    if previous != (true, view.third_person, view.focus) {
        let mode = if view.third_person { "third" } else { "first" };
        let focus = match view.focus { -1 => "mine", 1 => "dealer", _ => "normal" };
        info!("blackjack: immersive mode={mode} focus={focus}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blackjack::{tests::session, Coop};

    #[test]
    fn the_pov_binding_follows_the_controller_but_never_also_plays_a_card() {
        use GamepadButton::*;
        let mut bindings = Bindings::default();
        bindings.device = InputDevice::Controller;
        assert_eq!(bindings.pad(Control::TogglePov), Some(PadInput::Button(LeftTrigger)));
        assert!(use_pov(&bindings));
        bindings.set_pad(Control::TogglePov, Some(PadInput::Button(RightTrigger)));
        assert!(use_pov(&bindings));
        for b in [South, West, North, East, LeftTrigger2, RightTrigger2, DPadUp, DPadDown] {
            bindings.set_pad(Control::TogglePov, Some(PadInput::Button(b)));
            assert!(!use_pov(&bindings));
        }
    }

    #[test]
    fn toggle_pov_changes_the_seated_camera_once_and_right_click_does_not() {
        let mut app = App::new();
        let mut s = session();
        s.table_ref = Some(fnv_sim::FormId(42));
        let mut bindings = Bindings::default();
        bindings.device = InputDevice::Controller;
        app.insert_resource(bindings)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<Presentation>()
            .insert_resource(TweakSettings { immersive_blackjack: true, ..default() })
            .insert_resource(BlackjackScreen(Some(s)))
            .add_systems(Update, update);
        let pad = app.world_mut().spawn(Gamepad::default()).id();
        let mut press = |button, third| {
            let mut g = app.world_mut().get_mut::<Gamepad>(pad).unwrap();
            g.digital_mut().reset_all();
            g.digital_mut().press(button);
            app.update();
            assert_eq!(app.world().resource::<Presentation>().third_person, third);
            app.world_mut().get_mut::<Gamepad>(pad).unwrap().digital_mut().clear();
            app.update();
            assert_eq!(app.world().resource::<Presentation>().third_person, third);
        };
        press(GamepadButton::RightThumb, false);
        press(GamepadButton::LeftTrigger, true);
        press(GamepadButton::LeftTrigger, false);
    }

    #[test]
    fn view_is_optional_solo_only_and_resets_on_exit() {
        let mut app = App::new();
        let mut s = session();
        s.busy_until = 100.0;
        app.init_resource::<Presentation>().insert_resource(BlackjackScreen(Some(s))).add_systems(Update, update);
        app.update(); // No tweak, pad plugin, keyboard or aid in this app.
        assert!(!app.world().resource::<Presentation>().enabled);
        app.insert_resource(TweakSettings { immersive_blackjack: true, ..default() }).init_resource::<ButtonInput<KeyCode>>();
        app.update();
        assert!(!app.world().resource::<Presentation>().enabled, "standalone game");
        app.world_mut().resource_mut::<BlackjackScreen>().0.as_mut().unwrap().table_ref = Some(fnv_sim::FormId(42));
        app.update();
        assert_eq!(*app.world().resource::<Presentation>(), Presentation { enabled: true, ..default() });
        app.init_resource::<Bindings>().init_resource::<ButtonInput<MouseButton>>();
        app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::KeyF);
        app.update();
        assert!(!app.world().resource::<Presentation>().third_person, "F belongs to Hit");
        app.world_mut().resource_mut::<ButtonInput<MouseButton>>().press(MouseButton::Middle);
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.press(KeyCode::ArrowDown);
        keys.press(KeyCode::KeyI);
        app.update();
        let v = app.world().resource::<Presentation>();
        assert!(v.third_person);
        assert_eq!((v.focus, v.look), (-1, Vec2::Y));
        app.world_mut().resource_mut::<ButtonInput<MouseButton>>().reset_all();
        app.world_mut().resource_mut::<ButtonInput<KeyCode>>().reset_all();
        app.update();
        let v = app.world().resource::<Presentation>();
        assert_eq!((v.third_person, v.focus, v.look), (true, 0, Vec2::ZERO));
        app.insert_resource(BlackjackAid { camera: Some(false), focus: 1, ..default() });
        app.update();
        app.update();
        let v = app.world().resource::<Presentation>();
        assert_eq!((v.third_person, v.focus), (false, 1), "the aid holds inspection until normal");
        app.world_mut().resource_mut::<BlackjackScreen>().0.as_mut().unwrap().coop = Some(Coop::new(1, 0));
        app.update();
        assert_eq!(*app.world().resource::<Presentation>(), Presentation::default());
        let mut reopened = session();
        reopened.table_ref = Some(fnv_sim::FormId(43));
        app.world_mut().resource_mut::<BlackjackScreen>().0 = Some(reopened);
        app.update();
        let v = app.world().resource::<Presentation>();
        assert_eq!((v.enabled, v.third_person, v.focus), (true, false, 0));
        app.world_mut().resource_mut::<BlackjackScreen>().0 = None;
        app.update();
        assert!(!app.world().resource::<Presentation>().enabled);
    }
}
