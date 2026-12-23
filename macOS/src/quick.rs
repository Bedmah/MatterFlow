//! Personal, local suggestions. No message content, channel or post IDs are persisted.
use serde::{Deserialize, Serialize};
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Quick {
    pub favorites: Vec<String>,
    pub history: Vec<(String, u32, i64)>,
    #[serde(skip)]
    pub setup: bool,
    #[serde(skip)]
    pub loaded: bool,
    #[serde(skip)]
    pub dirty: bool,
}
fn same(a: &str, b: &str) -> bool {
    a == b
        || emojis::get_by_shortcode(display(a)).is_some_and(|x| {
            Some(x.as_str()) == emojis::get_by_shortcode(display(b)).map(|e| e.as_str())
        })
}
impl Quick {
    pub fn favorite(&self, n: &str) -> bool {
        self.favorites.iter().any(|a| same(a, n))
    }
    pub fn toggle(&mut self, n: String) {
        if self.favorite(&n) {
            self.favorites.retain(|v| !same(v, &n))
        } else if self.favorites.len() < 6 {
            self.favorites.push(n)
        }
        self.dirty = true;
    }
    pub fn record(&mut self, n: &str, now: i64) {
        let count = self
            .history
            .iter()
            .find(|r| same(&r.0, n))
            .map_or(1, |r| r.1.saturating_add(1));
        self.history.retain(|r| !same(&r.0, n));
        self.history.insert(0, (n.to_owned(), count, now));
        self.history.truncate(64);
        self.dirty = true;
    }
    pub fn top(&self, now: i64) -> Vec<String> {
        let mut v = self.history.iter().collect::<Vec<_>>();
        let rank = |r: &&(String, u32, i64)| {
            (1. + (r.1 as f64).ln_1p()) / (1. + now.saturating_sub(r.2).max(0) as f64 / 604800.)
        };
        v.sort_by(|a, b| rank(b).total_cmp(&rank(a)));
        let mut picks = Vec::<String>::new();
        for n in v.iter().map(|r| r.0.as_str()).chain([
            "+1", "heart", "joy", "fire", "tada", "eyes", "rocket", "clap", "ok_hand", "pray",
            "100", "smile",
        ]) {
            if !self.favorite(n) && !picks.iter().any(|v| same(v, n)) {
                picks.push(n.to_owned());
                if picks.len() == 5 {
                    break;
                }
            }
        }
        picks
    }
}
// Emoji library aliases and Mattermost API names are different namespaces.
// Map only differences, by Unicode sequence. Never rewrite a custom reaction.
pub fn standard(n: &str) -> Option<&str> {
    Some(match n {
        "smiling_face_with_three_hearts" => "smiling_face_with_3_hearts",
        "star_struck" => "star-struck",
        "hand_over_mouth" => "face_with_hand_over_mouth",
        "raised_eyebrow" => "face_with_raised_eyebrow",
        "vomiting_face" => "face_vomiting",
        "monocle_face" => "face_with_monocle",
        "cursing_face" => "face_with_symbols_on_mouth",
        "eye_speech_bubble" => "eye-in-speech-bubble",
        "love_you_gesture" => "i_love_you_hand_sign",
        "blond_haired_person" => "person_with_blond_hair",
        "person_red_hair" => "red_haired_person",
        "person_curly_hair" => "curly_haired_person",
        "person_white_hair" => "white_haired_person",
        "person_bald" => "bald_person",
        "blond_haired_woman" => "blond-haired-woman",
        "blond_haired_man" => "blond-haired-man",
        "frowning_person" => "person_frowning",
        "pouting_face" => "person_with_pouting_face",
        "ok_person" => "ok_woman",
        "ok_woman" => "woman-gesturing-ok",
        "tipping_hand_person" => "information_desk_person",
        "facepalm" => "face_palm",
        "police_officer" => "cop",
        "guard" => "guardsman",
        "guardsman" => "male-guard",
        "person_with_turban" => "man_with_turban",
        "man_with_turban" => "man-wearing-turban",
        "woman_with_headscarf" => "person_with_headscarf",
        "person_with_veil" => "bride_with_veil",
        "breast_feeding" => "breast-feeding",
        "superhero_man" => "male_superhero",
        "superhero_woman" => "female_superhero",
        "supervillain_man" => "male_supervillain",
        "supervillain_woman" => "female_supervillain",
        "mage_man" => "male_mage",
        "mage_woman" => "female_mage",
        "fairy_man" => "male_fairy",
        "fairy_woman" => "female_fairy",
        "vampire_man" => "male_vampire",
        "vampire_woman" => "female_vampire",
        "elf_man" => "male_elf",
        "elf_woman" => "female_elf",
        "genie_man" => "male_genie",
        "genie_woman" => "female_genie",
        "zombie_man" => "male_zombie",
        "zombie_woman" => "female_zombie",
        "standing_man" => "man_standing",
        "standing_woman" => "woman_standing",
        "kneeling_man" => "man_kneeling",
        "kneeling_woman" => "woman_kneeling",
        "woman_dancing" => "dancer",
        "sauna_person" => "person_in_steamy_room",
        "sauna_man" => "man_in_steamy_room",
        "sauna_woman" => "woman_in_steamy_room",
        "climbing" => "person_climbing",
        "climbing_man" => "man_climbing",
        "climbing_woman" => "woman_climbing",
        "golfing" => "golfer",
        "bouncing_ball_person" => "person_with_ball",
        "bouncing_ball_man" => "man-bouncing-ball",
        "bouncing_ball_woman" => "woman-bouncing-ball",
        "weight_lifting" => "weight_lifter",
        "cartwheeling" => "person_doing_cartwheel",
        "wrestling" => "wrestlers",
        "handball_person" => "handball",
        "juggling_person" => "juggling",
        "lotus_position" => "person_in_lotus_position",
        "lotus_position_man" => "man_in_lotus_position",
        "lotus_position_woman" => "woman_in_lotus_position",
        "zebra" => "zebra_face",
        "giraffe" => "giraffe_face",
        "mate" => "mate_drink",
        "umbrella" => "umbrella_with_rain_drops",
        "snowman" => "snowman_without_snow",
        "cricket_game" => "cricket_bat_and_ball",
        "yo_yo" => "yo-yo",
        "one_piece_swimsuit" => "one-piece_swimsuit",
        "swim_brief" => "briefs",
        "flat_shoe" => "womans_flat_shoe",
        "email" => "e-mail",
        "satellite" => "satellite_antenna",
        "eject_button" => "eject",
        "orange_circle" => "large_orange_circle",
        "yellow_circle" => "large_yellow_circle",
        "green_circle" => "large_green_circle",
        "purple_circle" => "large_purple_circle",
        "brown_circle" => "large_brown_circle",
        "red_square" => "large_red_square",
        "orange_square" => "large_orange_square",
        "yellow_square" => "large_yellow_square",
        "green_square" => "large_green_square",
        "blue_square" => "large_blue_square",
        "purple_square" => "large_purple_square",
        "brown_square" => "large_brown_square",
        "ascension_island" => "flag-ac",
        "bouvet_island" => "flag-bv",
        "clipperton_island" => "flag-cp",
        "diego_garcia" => "flag-dg",
        "ceuta_melilla" => "flag-ea",
        "heard_mcdonald_islands" => "flag-hm",
        "st_martin" => "flag-mf",
        "svalbard_jan_mayen" => "flag-sj",
        "tristan_da_cunha" => "flag-ta",
        "us_outlying_islands" => "flag-um",
        "united_nations" => "flag-un",
        "england" => "flag-england",
        "scotland" => "flag-scotland",
        "wales" => "flag-wales",
        "melting_face"
        | "face_with_open_eyes_and_hand_over_mouth"
        | "face_with_peeking_eye"
        | "saluting_face"
        | "dotted_line_face"
        | "face_in_clouds"
        | "face_exhaling"
        | "shaking_face"
        | "face_with_spiral_eyes"
        | "face_with_diagonal_mouth"
        | "face_holding_back_tears"
        | "heart_on_fire"
        | "mending_heart"
        | "pink_heart"
        | "light_blue_heart"
        | "grey_heart"
        | "rightwards_hand"
        | "leftwards_hand"
        | "palm_down_hand"
        | "palm_up_hand"
        | "leftwards_pushing_hand"
        | "rightwards_pushing_hand"
        | "hand_with_index_finger_and_thumb_crossed"
        | "index_pointing_at_the_viewer"
        | "heart_hands"
        | "biting_lip"
        | "man_beard"
        | "woman_beard"
        | "person_with_crown"
        | "pregnant_man"
        | "pregnant_person"
        | "troll"
        | "moose"
        | "donkey"
        | "wing"
        | "black_bird"
        | "goose"
        | "coral"
        | "jellyfish"
        | "lotus"
        | "hyacinth"
        | "empty_nest"
        | "nest_with_eggs"
        | "beans"
        | "ginger_root"
        | "pea_pod"
        | "pouring_liquid"
        | "jar"
        | "playground_slide"
        | "wheel"
        | "ring_buoy"
        | "mirror_ball"
        | "folding_hand_fan"
        | "hair_pick"
        | "maracas"
        | "flute"
        | "low_battery"
        | "crutch"
        | "x_ray"
        | "bubbles"
        | "hamsa"
        | "identification_card"
        | "khanda"
        | "wireless"
        | "heavy_equals_sign" => return None,
        _ => n,
    })
}
pub fn tones(n: &str) -> bool {
    matches!(
        n,
        "wave"
            | "raised_back_of_hand"
            | "raised_hand_with_fingers_splayed"
            | "hand"
            | "vulcan_salute"
            | "ok_hand"
            | "pinched_fingers"
            | "pinching_hand"
            | "v"
            | "crossed_fingers"
            | "i_love_you_hand_sign"
            | "metal"
            | "call_me_hand"
            | "point_left"
            | "point_right"
            | "point_up_2"
            | "middle_finger"
            | "point_down"
            | "point_up"
            | "+1"
            | "-1"
            | "fist_raised"
            | "fist_oncoming"
            | "fist_left"
            | "fist_right"
            | "clap"
            | "raised_hands"
            | "open_hands"
            | "palms_up_together"
            | "pray"
            | "writing_hand"
            | "nail_care"
            | "selfie"
            | "muscle"
            | "leg"
            | "foot"
            | "ear"
            | "ear_with_hearing_aid"
            | "nose"
            | "baby"
            | "child"
            | "boy"
            | "girl"
            | "adult"
            | "person_with_blond_hair"
            | "man"
            | "bearded_person"
            | "red_haired_man"
            | "curly_haired_man"
            | "white_haired_man"
            | "bald_man"
            | "woman"
            | "red_haired_woman"
            | "red_haired_person"
            | "curly_haired_woman"
            | "curly_haired_person"
            | "white_haired_woman"
            | "white_haired_person"
            | "bald_woman"
            | "bald_person"
            | "blond-haired-woman"
            | "blond-haired-man"
            | "older_adult"
            | "older_man"
            | "older_woman"
            | "person_frowning"
            | "frowning_man"
            | "frowning_woman"
            | "person_with_pouting_face"
            | "pouting_man"
            | "pouting_woman"
            | "no_good"
            | "no_good_man"
            | "no_good_woman"
            | "ok_woman"
            | "ok_man"
            | "woman-gesturing-ok"
            | "information_desk_person"
            | "tipping_hand_man"
            | "tipping_hand_woman"
            | "raising_hand"
            | "raising_hand_man"
            | "raising_hand_woman"
            | "deaf_person"
            | "deaf_man"
            | "deaf_woman"
            | "bow"
            | "bowing_man"
            | "bowing_woman"
            | "face_palm"
            | "man_facepalming"
            | "woman_facepalming"
            | "shrug"
            | "man_shrugging"
            | "woman_shrugging"
            | "health_worker"
            | "man_health_worker"
            | "woman_health_worker"
            | "student"
            | "man_student"
            | "woman_student"
            | "teacher"
            | "man_teacher"
            | "woman_teacher"
            | "judge"
            | "man_judge"
            | "woman_judge"
            | "farmer"
            | "man_farmer"
            | "woman_farmer"
            | "cook"
            | "man_cook"
            | "woman_cook"
            | "mechanic"
            | "man_mechanic"
            | "woman_mechanic"
            | "factory_worker"
            | "man_factory_worker"
            | "woman_factory_worker"
            | "office_worker"
            | "man_office_worker"
            | "woman_office_worker"
            | "scientist"
            | "man_scientist"
            | "woman_scientist"
            | "technologist"
            | "man_technologist"
            | "woman_technologist"
            | "singer"
            | "man_singer"
            | "woman_singer"
            | "artist"
            | "man_artist"
            | "woman_artist"
            | "pilot"
            | "man_pilot"
            | "woman_pilot"
            | "astronaut"
            | "man_astronaut"
            | "woman_astronaut"
            | "firefighter"
            | "man_firefighter"
            | "woman_firefighter"
            | "cop"
            | "policeman"
            | "policewoman"
            | "male_detective"
            | "female_detective"
            | "guardsman"
            | "male-guard"
            | "guardswoman"
            | "ninja"
            | "construction_worker"
            | "construction_worker_man"
            | "construction_worker_woman"
            | "prince"
            | "princess"
            | "man_with_turban"
            | "man-wearing-turban"
            | "woman_with_turban"
            | "man_with_gua_pi_mao"
            | "person_with_headscarf"
            | "person_in_tuxedo"
            | "man_in_tuxedo"
            | "woman_in_tuxedo"
            | "bride_with_veil"
            | "man_with_veil"
            | "woman_with_veil"
            | "pregnant_woman"
            | "breast-feeding"
            | "woman_feeding_baby"
            | "man_feeding_baby"
            | "person_feeding_baby"
            | "angel"
            | "santa"
            | "mrs_claus"
            | "mx_claus"
            | "superhero"
            | "male_superhero"
            | "female_superhero"
            | "supervillain"
            | "male_supervillain"
            | "female_supervillain"
            | "mage"
            | "male_mage"
            | "female_mage"
            | "fairy"
            | "male_fairy"
            | "female_fairy"
            | "vampire"
            | "male_vampire"
            | "female_vampire"
            | "merperson"
            | "merman"
            | "mermaid"
            | "elf"
            | "male_elf"
            | "female_elf"
            | "massage"
            | "massage_man"
            | "massage_woman"
            | "haircut"
            | "haircut_man"
            | "haircut_woman"
            | "walking"
            | "walking_man"
            | "walking_woman"
            | "standing_person"
            | "man_standing"
            | "woman_standing"
            | "kneeling_person"
            | "man_kneeling"
            | "woman_kneeling"
            | "person_with_probing_cane"
            | "man_with_probing_cane"
            | "woman_with_probing_cane"
            | "person_in_motorized_wheelchair"
            | "man_in_motorized_wheelchair"
            | "woman_in_motorized_wheelchair"
            | "person_in_manual_wheelchair"
            | "man_in_manual_wheelchair"
            | "woman_in_manual_wheelchair"
            | "runner"
            | "running_man"
            | "running_woman"
            | "dancer"
            | "man_dancing"
            | "business_suit_levitating"
            | "person_in_steamy_room"
            | "man_in_steamy_room"
            | "woman_in_steamy_room"
            | "person_climbing"
            | "man_climbing"
            | "woman_climbing"
            | "horse_racing"
            | "snowboarder"
            | "golfer"
            | "golfing_man"
            | "golfing_woman"
            | "surfer"
            | "surfing_man"
            | "surfing_woman"
            | "rowboat"
            | "rowing_man"
            | "rowing_woman"
            | "swimmer"
            | "swimming_man"
            | "swimming_woman"
            | "person_with_ball"
            | "man-bouncing-ball"
            | "woman-bouncing-ball"
            | "weight_lifter"
            | "weight_lifting_man"
            | "weight_lifting_woman"
            | "bicyclist"
            | "biking_man"
            | "biking_woman"
            | "mountain_bicyclist"
            | "mountain_biking_man"
            | "mountain_biking_woman"
            | "person_doing_cartwheel"
            | "man_cartwheeling"
            | "woman_cartwheeling"
            | "water_polo"
            | "man_playing_water_polo"
            | "woman_playing_water_polo"
            | "handball"
            | "man_playing_handball"
            | "woman_playing_handball"
            | "juggling"
            | "man_juggling"
            | "woman_juggling"
            | "person_in_lotus_position"
            | "man_in_lotus_position"
            | "woman_in_lotus_position"
            | "bath"
            | "two_women_holding_hands"
            | "couple"
            | "two_men_holding_hands"
    )
}
pub fn display(n: &str) -> &str {
    match n {
        "smiling_face_with_3_hearts" => "smiling_face_with_three_hearts",
        "star-struck" => "star_struck",
        "face_with_hand_over_mouth" => "hand_over_mouth",
        "face_with_raised_eyebrow" => "raised_eyebrow",
        "face_vomiting" => "vomiting_face",
        "face_with_monocle" => "monocle_face",
        "face_with_symbols_on_mouth" => "cursing_face",
        "eye-in-speech-bubble" => "eye_speech_bubble",
        "i_love_you_hand_sign" => "love_you_gesture",
        "person_with_blond_hair" => "blond_haired_person",
        "red_haired_person" => "person_red_hair",
        "curly_haired_person" => "person_curly_hair",
        "white_haired_person" => "person_white_hair",
        "bald_person" => "person_bald",
        "blond-haired-woman" => "blond_haired_woman",
        "blond-haired-man" => "blond_haired_man",
        "person_frowning" => "frowning_person",
        "person_with_pouting_face" => "pouting_face",
        "ok_woman" => "ok_person",
        "woman-gesturing-ok" => "ok_woman",
        "information_desk_person" => "tipping_hand_person",
        "face_palm" => "facepalm",
        "cop" => "police_officer",
        "guardsman" => "guard",
        "male-guard" => "guardsman",
        "man_with_turban" => "person_with_turban",
        "man-wearing-turban" => "man_with_turban",
        "person_with_headscarf" => "woman_with_headscarf",
        "bride_with_veil" => "person_with_veil",
        "breast-feeding" => "breast_feeding",
        "male_superhero" => "superhero_man",
        "female_superhero" => "superhero_woman",
        "male_supervillain" => "supervillain_man",
        "female_supervillain" => "supervillain_woman",
        "male_mage" => "mage_man",
        "female_mage" => "mage_woman",
        "male_fairy" => "fairy_man",
        "female_fairy" => "fairy_woman",
        "male_vampire" => "vampire_man",
        "female_vampire" => "vampire_woman",
        "male_elf" => "elf_man",
        "female_elf" => "elf_woman",
        "male_genie" => "genie_man",
        "female_genie" => "genie_woman",
        "male_zombie" => "zombie_man",
        "female_zombie" => "zombie_woman",
        "man_standing" => "standing_man",
        "woman_standing" => "standing_woman",
        "man_kneeling" => "kneeling_man",
        "woman_kneeling" => "kneeling_woman",
        "dancer" => "woman_dancing",
        "person_in_steamy_room" => "sauna_person",
        "man_in_steamy_room" => "sauna_man",
        "woman_in_steamy_room" => "sauna_woman",
        "person_climbing" => "climbing",
        "man_climbing" => "climbing_man",
        "woman_climbing" => "climbing_woman",
        "golfer" => "golfing",
        "person_with_ball" => "bouncing_ball_person",
        "man-bouncing-ball" => "bouncing_ball_man",
        "woman-bouncing-ball" => "bouncing_ball_woman",
        "weight_lifter" => "weight_lifting",
        "person_doing_cartwheel" => "cartwheeling",
        "wrestlers" => "wrestling",
        "handball" => "handball_person",
        "juggling" => "juggling_person",
        "person_in_lotus_position" => "lotus_position",
        "man_in_lotus_position" => "lotus_position_man",
        "woman_in_lotus_position" => "lotus_position_woman",
        "zebra_face" => "zebra",
        "giraffe_face" => "giraffe",
        "mate_drink" => "mate",
        "umbrella_with_rain_drops" => "umbrella",
        "snowman_without_snow" => "snowman",
        "cricket_bat_and_ball" => "cricket_game",
        "yo-yo" => "yo_yo",
        "one-piece_swimsuit" => "one_piece_swimsuit",
        "briefs" => "swim_brief",
        "womans_flat_shoe" => "flat_shoe",
        "e-mail" => "email",
        "satellite_antenna" => "satellite",
        "eject" => "eject_button",
        "large_orange_circle" => "orange_circle",
        "large_yellow_circle" => "yellow_circle",
        "large_green_circle" => "green_circle",
        "large_purple_circle" => "purple_circle",
        "large_brown_circle" => "brown_circle",
        "large_red_square" => "red_square",
        "large_orange_square" => "orange_square",
        "large_yellow_square" => "yellow_square",
        "large_green_square" => "green_square",
        "large_blue_square" => "blue_square",
        "large_purple_square" => "purple_square",
        "large_brown_square" => "brown_square",
        "flag-ac" => "ascension_island",
        "flag-bv" => "bouvet_island",
        "flag-cp" => "clipperton_island",
        "flag-dg" => "diego_garcia",
        "flag-ea" => "ceuta_melilla",
        "flag-hm" => "heard_mcdonald_islands",
        "flag-mf" => "st_martin",
        "flag-sj" => "svalbard_jan_mayen",
        "flag-ta" => "tristan_da_cunha",
        "flag-um" => "us_outlying_islands",
        "flag-un" => "united_nations",
        "flag-england" => "england",
        "flag-scotland" => "scotland",
        "flag-wales" => "wales",
        _ => n,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quick_mapping_and_history() {
        assert_eq!(
            standard("smiling_face_with_three_hearts"),
            Some("smiling_face_with_3_hearts")
        );
        assert_eq!(
            display("smiling_face_with_3_hearts"),
            "smiling_face_with_three_hearts"
        );
        let mut q = Quick::default();
        for _ in 0..10 {
            q.record("joy", 0)
        }
        q.record("party_custom", 1_000_000_000);
        q.toggle("thumbsup".into());
        let v = q.top(1_000_000_000);
        assert_eq!(v[0], "party_custom");
        assert_eq!(v.len(), 5);
        assert!(!v.contains(&"+1".to_string()));
        q.record("fire", 1_000_000_001);
        q.record("fire", 1_000_000_002);
        assert_eq!(q.top(1_000_000_002)[0], "fire");
    }
}
