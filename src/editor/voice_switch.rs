//! The voice name, which is also its mute switch: playing, the name glows like a neon tube;
//! muted, the tube is off and only the dull print is left.
//!
//! A click flips the Mute parameter as one host gesture, so it can be automated.

use nih_plug::prelude::Param;
use nih_plug_vizia::vizia::prelude::*;
use nih_plug_vizia::widgets::param_base::ParamWidgetBase;

use super::worn::WornLabel;

pub struct VoiceSwitch {
    param_base: ParamWidgetBase,
}

impl VoiceSwitch {
    /// `params_to_param` maps to the voice's Mute parameter.
    pub fn new<'a, L, Params, P, FMap>(
        cx: &'a mut Context,
        label: &'static str,
        params: L,
        params_to_param: FMap,
    ) -> Handle<'a, Self>
    where
        L: Lens<Target = Params> + Copy,
        Params: 'static,
        P: Param + 'static,
        FMap: Fn(&Params) -> &P + Copy + 'static,
    {
        let param_base = ParamWidgetBase::new(cx, params, params_to_param);
        let playing = ParamWidgetBase::make_lens(params, params_to_param, |param| {
            param.unmodulated_normalized_value() < 0.5
        });

        Self { param_base }
            .build(cx, |cx| {
                // The halo is part of the label, so it is rebuilt when the tube switches.
                Binding::new(cx, playing, move |cx, playing| {
                    let label = if playing.get(cx) {
                        WornLabel::glowing(cx, label)
                    } else {
                        WornLabel::new(cx, label)
                    };
                    label.class("voice-label").hoverable(false);
                });
            })
            .toggle_class("on", playing)
    }
}

impl View for VoiceSwitch {
    fn element(&self) -> Option<&'static str> {
        Some("voice-switch")
    }

    fn event(&mut self, cx: &mut EventContext, event: &mut Event) {
        event.map(|window_event, meta| {
            if let WindowEvent::MouseDown(MouseButton::Left) = window_event {
                let muted = self.param_base.unmodulated_normalized_value() >= 0.5;
                self.param_base.begin_set_parameter(cx);
                self.param_base.set_normalized_value(cx, if muted { 0.0 } else { 1.0 });
                self.param_base.end_set_parameter(cx);
                meta.consume();
            }
        });
    }
}
