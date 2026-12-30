//! "Learn words": pick a topic, click a word, and its picture (or a mask on the teacher's
//! face, or the weather itself) comes on with the word under it. Next / Back step through
//! the topic, and the word can wait hidden until the students have guessed it.

use super::*;

/// What shows a word.
#[derive(Clone, Copy, PartialEq)]
pub enum Show {
    /// An effect from MarkCam's packs, `<category>/<file>` (`library::Item::org_key`).
    /// Face stickers go on the face, the others beside the teacher.
    Pic(&'static str),
    Anim(AnimKind),
}
use Show::{Anim as A, Pic as P};

pub struct Word {
    pub en: &'static str,
    pub zh: &'static str,
    pub show: Show,
}

const fn w(en: &'static str, zh: &'static str, show: Show) -> Word {
    Word { en, zh, show }
}

pub const TOPICS: &[(&str, &[Word])] = &[
    ("Animals", &[
        w("dog", "狗", P("Animals/Dog.webp")), w("cat", "猫", P("Animals/Cat.png")), w("bird", "鸟", P("Animals/Bird.webp")), w("fish", "鱼", P("Animals/Fish.png")),
        w("rabbit", "兔子", P("Animals/Rabbit.webp")), w("mouse", "老鼠", P("Animals/Mouse.png")), w("horse", "马", P("Animals/Horse.webp")), w("cow", "奶牛", P("Animals/Cow.png")),
        w("pig", "猪", P("Animals/Pig.webp")), w("sheep", "绵羊", P("Animals/Sheep.png")), w("goat", "山羊", P("Animals/Goat.webp")), w("duck", "鸭子", P("Animals/Duck.png")),
        w("chicken", "鸡", P("Animals/Chicken.png")), w("frog", "青蛙", P("Animals/Frog.png")), w("lion", "狮子", P("Animals/Lion.png")), w("monkey", "猴子", P("Animals/Monkey.webp")),
        w("elephant", "大象", P("Animals/Elephant.png")), w("giraffe", "长颈鹿", P("Animals/Giraffe.png")), w("zebra", "斑马", P("Animals/Zebra.png")), w("hippo", "河马", P("Animals/Hippo.png")),
        w("kangaroo", "袋鼠", P("Animals/Kangaroo.png")), w("camel", "骆驼", P("Animals/Camel.png")), w("crocodile", "鳄鱼", P("Animals/Crocodile.webp")), w("snake", "蛇", P("Animals/Snake.webp")),
        w("turtle", "乌龟", P("Animals/Turtle.webp")), w("penguin", "企鹅", P("Animals/Penguin.webp")), w("dolphin", "海豚", P("Animals/Dolphin.webp")), w("whale", "鲸鱼", P("Animals/Whale.webp")),
        w("shark", "鲨鱼", P("Animals/Shark.webp")), w("octopus", "章鱼", P("Animals/Octopus.webp")), w("crab", "螃蟹", P("Animals/Crab.webp")), w("bee", "蜜蜂", P("Animals/Bee.webp")),
        w("butterfly", "蝴蝶", P("Animals/Butterfly.webp")), w("spider", "蜘蛛", P("Animals/Spider.webp")), w("snail", "蜗牛", P("Animals/Snail.webp")), w("dinosaur", "恐龙", P("Animals/Dinosaur.webp")),
    ]),
    ("I am an animal (mask)", &[
        w("bear", "熊", P("Animal masks/Bear.webp")), w("cat", "猫", P("Animal masks/Cat.webp")), w("dog", "狗", P("Animal masks/Dog.png")), w("rabbit", "兔子", P("Animal masks/Rabbit.png")),
        w("lion", "狮子", P("Animal masks/Lion.webp")), w("tiger", "老虎", P("Animal masks/Tiger.png")), w("monkey", "猴子", P("Animal masks/Monkey.png")), w("panda", "熊猫", P("Animal masks/Panda.webp")),
        w("pig", "猪", P("Animal masks/Pig.png")), w("cow", "奶牛", P("Animal masks/Cow.webp")), w("horse", "马", P("Animal masks/Horse.png")), w("chicken", "鸡", P("Animal masks/Chicken.png")),
        w("frog", "青蛙", P("Animal masks/Frog.webp")), w("mouse", "老鼠", P("Animal masks/Mouse.png")), w("hamster", "仓鼠", P("Animal masks/Hamster.png")), w("fox", "狐狸", P("Animal masks/Fox.webp")),
        w("wolf", "狼", P("Animal masks/Wolf.webp")), w("koala", "考拉", P("Animal masks/Koala.png")), w("owl", "猫头鹰", P("Animal masks/Owl.png")), w("penguin", "企鹅", P("Animal masks/Penguin.png")),
        w("dragon", "龙", P("Animal masks/Dragon.png")), w("unicorn", "独角兽", P("Animal masks/Unicorn.webp")),
    ]),
    ("Body parts", &[
        w("body", "身体", P("Body parts/Body.png")), w("head", "头", P("Body parts/Head.png")), w("hair", "头发", P("Body parts/Hair.png")), w("face", "脸", P("Body parts/Face.png")), w("forehead", "额头", P("Body parts/Forehead.png")), w("eyebrow", "眉毛", P("Body parts/Eyebrow.png")),
        w("eye", "眼睛", P("Body parts/Eye.png")), w("ear", "耳朵", P("Body parts/Ear.png")), w("nose", "鼻子", P("Body parts/Nose.png")), w("cheek", "脸颊", P("Body parts/Cheek.png")),
        w("mouth", "嘴巴", P("Body parts/Mouth.png")), w("teeth", "牙齿", P("Body parts/Teeth.png")), w("tooth", "牙", P("Body parts/Tooth.png")), w("tongue", "舌头", P("Body parts/Tongue.png")),
        w("chin", "下巴", P("Body parts/Chin.png")), w("neck", "脖子", P("Body parts/Neck.png")), w("shoulder", "肩膀", P("Body parts/Shoulder.png")), w("chest", "胸", P("Body parts/Chest.png")),
        w("back", "背", P("Body parts/Back.png")), w("tummy", "肚子", P("Body parts/Tummy.png")), w("arm", "胳膊", P("Body parts/Arm.png")), w("elbow", "胳膊肘", P("Body parts/Elbow.png")), w("wrist", "手腕", P("Body parts/Wrist.png")), w("hand", "手", P("Body parts/Hand.png")),
        w("fingers", "手指", P("Body parts/Fingers.png")), w("thumb", "大拇指", P("Body parts/Thumb.png")), w("leg", "腿", P("Body parts/Leg.png")), w("knee", "膝盖", P("Body parts/Knee.png")),
        w("ankle", "脚踝", P("Body parts/Ankle.png")), w("foot", "脚", P("Body parts/Foot.png")), w("heel", "脚后跟", P("Body parts/Heel.png")), w("toes", "脚趾", P("Body parts/Toes.png")), w("bone", "骨头", P("Body parts/Bone.png")), w("brain", "大脑", P("Body parts/Brain.png")),
        w("heart", "心脏", P("Body parts/Heart (organ).png")), w("lungs", "肺", P("Body parts/Lungs.png")),
    ]),
    ("Feelings", &[
        w("happy", "高兴", P("Reactions/Happy.webp")), w("sad", "难过", P("Reactions/Sad.webp")), w("angry", "生气", P("Reactions/Angry.webp")), w("scared", "害怕", P("Reactions/Scared.webp")),
        w("surprised", "惊讶", P("Reactions/Surprised.webp")), w("tired", "累", P("Reactions/Tired.webp")), w("sleepy", "困", P("Reactions/Yawning.webp")), w("hot", "热", P("Reactions/Too hot.webp")),
        w("cold", "冷", P("Reactions/Freezing.webp")), w("dizzy", "头晕", P("Reactions/Dizzy.webp")), w("embarrassed", "尴尬", P("Reactions/Embarrassed.webp")), w("disappointed", "失望", P("Reactions/Disappointed.webp")),
        w("silly", "傻傻的", P("Reactions/Crazy.webp")), w("in love", "恋爱", P("Reactions/In love.webp")),
    ]),
    ("Fruit and vegetables", &[
        w("apple", "苹果", P("Food/Apple.webp")), w("banana", "香蕉", P("Food/Banana.png")), w("orange", "橙子", P("Food/Orange.webp")), w("pear", "梨", P("Food/Pear.png")),
        w("grapes", "葡萄", P("Food/Grapes.webp")), w("strawberry", "草莓", P("Food/Strawberry.webp")), w("cherries", "樱桃", P("Food/Cherries.png")), w("lemon", "柠檬", P("Food/Lemon.png")),
        w("pineapple", "菠萝", P("Food/Pineapple.png")), w("watermelon", "西瓜", P("Food/Watermelon.webp")), w("avocado", "牛油果", P("Food/Avocado.webp")), w("tomato", "西红柿", P("Food/Tomato.png")),
        w("potato", "土豆", P("Food/Potato.png")), w("carrot", "胡萝卜", P("Food/Carrot.webp")), w("corn", "玉米", P("Food/Corn.webp")), w("broccoli", "西兰花", P("Food/Broccoli.webp")),
    ]),
    ("Food and drinks", &[
        w("bread", "面包", P("Food/Bread.png")), w("egg", "鸡蛋", P("Food/Egg.png")), w("cheese", "奶酪", P("Food/Cheese.webp")), w("milk", "牛奶", P("Food/Milk.png")),
        w("coffee", "咖啡", P("Food/Coffee.webp")), w("sandwich", "三明治", P("Food/Sandwich.png")), w("pizza", "披萨", P("Food/Pizza.webp")), w("burger", "汉堡", P("Food/Burger.webp")),
        w("hot dog", "热狗", P("Food/Hot dog.webp")), w("French fries", "薯条", P("Food/French fries.png")), w("spaghetti", "意大利面", P("Food/Spaghetti.png")), w("popcorn", "爆米花", P("Food/Popcorn.webp")),
        w("cake", "蛋糕", P("Food/Cake.png")), w("cookie", "饼干", P("Food/Cookie.webp")), w("doughnut", "甜甜圈", P("Food/Doughnut.webp")), w("chocolate", "巧克力", P("Food/Chocolate.png")),
        w("candy", "糖果", P("Food/Candy.png")), w("ice cream", "冰淇淋", P("Food/Ice cream.webp")),
    ]),
    ("Transport", &[
        w("car", "汽车", P("Things and places/Car.webp")), w("bus", "公共汽车", P("Things and places/Bus.webp")), w("bicycle", "自行车", P("Things and places/Bicycle.webp")), w("train", "火车", P("Things and places/Train.png")),
        w("airplane", "飞机", P("Things and places/Airplane.webp")), w("ship", "轮船", P("Things and places/Ship.png")), w("helicopter", "直升机", P("Things and places/Helicopter.png")), w("police car", "警车", P("Things and places/Police car.png")),
        w("fire engine", "消防车", P("Things and places/Fire engine.png")), w("ambulance", "救护车", P("Things and places/Ambulance.png")), w("tractor", "拖拉机", P("Things and places/Tractor.png")), w("racing car", "赛车", P("Things and places/Racing car.png")),
        w("rocket", "火箭", P("Hands and stickers/Rocket.webp")), w("UFO", "飞碟", P("Things and places/UFO.webp")),
    ]),
    ("School things", &[
        w("book", "书", P("Things and places/Book.png")), w("notebook", "笔记本", P("Things and places/Notebook.png")), w("pencil", "铅笔", P("Hands and stickers/Pencil.webp")), w("crayon", "蜡笔", P("Things and places/Crayon.png")),
        w("ruler", "尺子", P("Things and places/Ruler.png")), w("scissors", "剪刀", P("Things and places/Scissors.png")), w("backpack", "书包", P("Things and places/Backpack.png")), w("blackboard", "黑板", P("Things and places/Blackboard.png")),
        w("laptop", "笔记本电脑", P("Things and places/Laptop.webp")), w("clock", "闹钟", P("Hands and stickers/Alarm clock.webp")), w("bell", "铃", P("Hands and stickers/Bell.webp")), w("school", "学校", P("Things and places/School.png")),
    ]),
    ("Toys, music and sport", &[
        w("teddy bear", "泰迪熊", P("Things and places/Teddy bear.png")), w("kite", "风筝", P("Things and places/Kite.png")), w("yo-yo", "悠悠球", P("Things and places/Yo-yo.png")), w("dice", "骰子", P("Things and places/Dice.webp")),
        w("balloon", "气球", P("Hands and stickers/Balloon.webp")), w("football", "足球", P("Things and places/Football.webp")), w("basketball", "篮球", P("Things and places/Basketball.webp")), w("baseball", "棒球", P("Things and places/Baseball.webp")),
        w("tennis", "网球", P("Things and places/Tennis.webp")), w("guitar", "吉他", P("Things and places/Guitar.webp")), w("violin", "小提琴", P("Things and places/Violin.webp")), w("drum", "鼓", P("Things and places/Drum.webp")),
        w("trumpet", "小号", P("Things and places/Trumpet.webp")), w("camera", "相机", P("Things and places/Camera.webp")), w("television", "电视", P("Things and places/Television.webp")), w("umbrella", "雨伞", P("Things and places/Umbrella.png")),
    ]),
    ("Places and nature", &[
        w("house", "房子", P("Things and places/House.webp")), w("school", "学校", P("Things and places/School.png")), w("hospital", "医院", P("Things and places/Hospital.png")), w("beach", "海滩", P("Things and places/Beach.png")),
        w("mountain", "山", P("Things and places/Mountain.png")), w("volcano", "火山", P("Things and places/Volcano.webp")), w("tree", "树", P("Things and places/Tree.png")), w("flower", "花", P("Things and places/Flower.png")),
        w("rose", "玫瑰", P("Things and places/Rose.png")), w("sun", "太阳", P("Things and places/Sun.png")), w("moon", "月亮", P("Things and places/Moon.png")), w("star", "星星", P("Hands and stickers/Star.webp")),
        w("Earth", "地球", P("Hands and stickers/Earth.webp")),
    ]),
    ("Weather", &[
        w("sunny", "晴朗的", A(AnimKind::Sunshine)), w("rainy", "下雨的", A(AnimKind::Rain)), w("snowy", "下雪的", A(AnimKind::Snow)), w("windy", "刮风的", A(AnimKind::Wind)),
        w("stormy", "暴风雨的", A(AnimKind::Storm)), w("foggy", "有雾的", A(AnimKind::Fog)), w("hot", "热", A(AnimKind::HotDay)), w("cold", "冷", A(AnimKind::Frost)),
        w("day", "白天", A(AnimKind::Bright)), w("night", "夜晚", A(AnimKind::Night)),
    ]),
    ("Who am I? (mask)", &[
        w("baby", "婴儿", P("Characters/Baby.png")), w("old man", "老爷爷", P("Characters/Old man.png")), w("old woman", "老奶奶", P("Characters/Old woman.png")), w("clown", "小丑", P("Characters/Clown.webp")),
        w("robot", "机器人", P("Characters/Robot.webp")), w("astronaut", "宇航员", P("Characters/Astronaut.png")), w("wizard", "巫师", P("Characters/Wizard.png")), w("alien", "外星人", P("Characters/Alien.webp")),
        w("ghost", "鬼", P("Characters/Ghost.webp")), w("vampire", "吸血鬼", P("Characters/Vampire.png")), w("zombie", "僵尸", P("Characters/Zombie.png")), w("Santa Claus", "圣诞老人", P("Characters/Santa.png")),
    ]),
    ("Numbers", &[
        w("one", "一", P("Letters and numbers/Number 1.png")), w("two", "二", P("Letters and numbers/Number 2.png")), w("three", "三", P("Letters and numbers/Number 3.png")), w("four", "四", P("Letters and numbers/Number 4.png")),
        w("five", "五", P("Letters and numbers/Number 5.png")), w("six", "六", P("Letters and numbers/Number 6.png")), w("seven", "七", P("Letters and numbers/Number 7.png")), w("eight", "八", P("Letters and numbers/Number 8.png")),
        w("nine", "九", P("Letters and numbers/Number 9.png")), w("ten", "十", P("Letters and numbers/Number 10.png")),
    ]),
];

/// Words with a picture of a thing (for the hidden picture): the word and its effect.
pub fn things() -> Vec<(&'static str, &'static str)> {
    let thing = |k: &str| ["Animals/", "Food/", "Things and places/"].iter().any(|c| k.starts_with(c));
    TOPICS.iter().flat_map(|t| t.1).filter_map(|w| if let P(k) = w.show { thing(k).then_some((w.en, k)) } else { None }).collect()
}

/// How much of the word is on the picture before it is shown.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum Hint {
    #[default]
    Word,
    /// "l _ _ _"
    First,
    /// "?"
    Hidden,
}

/// The word as the students see it.
fn hinted(word: &str, hint: Hint) -> String {
    match hint {
        Hint::Word => word.to_string(),
        Hint::Hidden => "?".into(),
        Hint::First => word
            .split(' ')
            .map(|part| part.chars().enumerate().map(|(i, c)| if i == 0 || !c.is_alphanumeric() { c.to_string() } else { " _".into() }).collect::<String>())
            .collect::<Vec<_>>()
            .join("   "),
    }
}

/// The page's choices (saved) and where the lesson is.
#[derive(Default)]
pub struct Lesson {
    /// Open topic.
    pub topic: Option<usize>,
    /// The words of the topic in the order Next goes through them.
    order: Vec<usize>,
    /// Position in `order`.
    at: usize,
    /// The hidden word has been shown.
    open: bool,
    /// Load this word's picture (done without holding the pipeline).
    due: bool,
    pub hint: Hint,
    pub zh: bool,
    pub right: bool,
}

impl Lesson {
    fn open_topic(&mut self, t: usize) {
        self.topic = Some(t);
        self.order = (0..TOPICS[t].1.len()).collect();
        self.at = 0;
    }

    pub fn word(&self) -> Option<&'static Word> {
        TOPICS[self.topic?].1.get(*self.order.get(self.at)?)
    }

    fn step(&mut self, by: isize) {
        let n = self.order.len() as isize;
        if n > 0 {
            self.at = (self.at as isize + by).rem_euclid(n) as usize;
            self.go();
        }
    }

    fn go(&mut self) {
        self.open = false;
        self.due = true;
    }

    fn shown(&self) -> Hint {
        if self.open { Hint::Word } else { self.hint }
    }

    fn banner(&self, word: &Word) -> banner::BannerDef {
        let hint = self.shown();
        banner::BannerDef {
            title: hinted(word.en, hint),
            subtitle: if self.zh && hint == Hint::Word { word.zh.into() } else { String::new() },
            style: banner::Style::Candy,
            color: self.at % banner::COLORS.len(),
            icon: String::new(),
            place: if self.right { banner::Place::Right } else { banner::Place::Left },
            stay: 0,
            size: 0.2,
        }
    }
}

impl Fx {
    /// Take the current word (picture, weather, caption) off the picture.
    pub fn clear_word(&mut self) {
        if !self.word_on {
            return;
        }
        self.word_on = false;
        self.card = None;
        if let Some(k) = self.word_anim.take() {
            self.anims.retain(|a| a.kind != k);
        }
        if let Some(b) = &mut self.word {
            b.hide();
        }
    }

    /// Where the word's picture goes: above the caption, clear of the sides a 4:3 app trims.
    pub fn place_card(&mut self, w: u32, h: u32, inset: f32) {
        let right = self.card_right;
        let Some(o) = self.card.as_mut().filter(|o| !o.follows_face()) else { return };
        let Some(f) = o.frames.first() else { return };
        let hf = 0.46;
        let wf = hf * f.w as f32 / f.h.max(1) as f32 * h as f32 / w.max(1) as f32;
        let edge = 0.05 + inset;
        o.scale = 1.0;
        o.size = [wf, hf];
        o.pos = [if right { 1.0 - edge - wf } else { edge }, 0.24];
    }
}

impl Studio {
    /// The picture of the word that was asked for (`None`: nothing to do).
    pub fn load_word(&mut self) -> Option<Option<Overlay>> {
        if !std::mem::take(&mut self.lesson.due) {
            return None;
        }
        let word = self.lesson.word()?;
        let P(key) = word.show else { return Some(None) };
        let Some(item) = self.lib.item(key) else {
            self.load_err = Some(format!("the picture for “{}” was deleted (Effects → Restore deleted effects)", word.en));
            return Some(None);
        };
        match overlay_from_file(&item.r.file) {
            Ok(mut o) => {
                if self.face_models.is_none() {
                    o.anchor = None; // no face to follow: beside the teacher
                }
                Some(Some(o))
            }
            Err(e) => {
                self.load_err = Some(format!("load failed: {e}"));
                Some(None)
            }
        }
    }

    /// A picture for the hidden picture reward, if it needs one. Loaded without holding the
    /// pipeline.
    pub fn load_hidden(&mut self) {
        let all = things();
        let n = {
            let mut fx = self.fx.lock().unwrap();
            if !fx.tools.wants_picture() {
                return;
            }
            fx.tools.pick(all.len())
        };
        // Its picture may have been deleted: the next one that is there.
        let found = (0..all.len()).find_map(|i| {
            let (word, key) = all[(n + i) % all.len()];
            let o = overlay_from_file(&self.lib.item(key)?.r.file).ok()?;
            let f = o.frames.first()?;
            Some((word, rewards::pixmap(&f.rgba, f.w, f.h)?))
        });
        let mut fx = self.fx.lock().unwrap();
        match found {
            Some((word, pic)) => fx.tools.hide_picture(word, Some(pic)),
            None => fx.tools.hide_picture("", None),
        }
    }

    /// Put the current word on the picture, with what `load_word` got.
    pub fn show_word(&mut self, fx: &mut Fx, card: Option<Overlay>) {
        let Some(word) = self.lesson.word() else { return };
        fx.clear_word();
        if fx.opposite.is_some() {
            fx.set_opposite(None);
        }
        fx.card = card;
        fx.card_right = self.lesson.right;
        if let A(k) = word.show {
            // Already on by itself: leave it to the user.
            if !fx.anims.iter().any(|a| a.kind == k) {
                fx.anims.push(ovc_effects::anim::Anim::new(k));
                fx.word_anim = Some(k);
            }
        }
        fx.word = Some(banner::Live::new(self.lesson.banner(word), None));
        fx.word_on = true;
    }

    /// The caption again after a change (shown, another side, with Chinese).
    fn redraw_word(&mut self, fx: &mut Fx) {
        fx.card_right = self.lesson.right;
        if let (true, Some(word), Some(b)) = (fx.word_on, self.lesson.word(), &mut fx.word) {
            b.update(self.lesson.banner(word), None);
        }
    }

    pub fn word_again(&mut self) {
        self.lesson.due = true;
    }

    /// The Learn words page.
    pub fn words_ui(&mut self, ui: &mut egui::Ui, fx: &mut Fx) {
        let Some(t) = self.lesson.topic else {
            ui.label(egui::RichText::new("Pick a topic, then a word: its picture comes on with the word under it.").color(theme::text_dim()));
            ui.add_space(4.0);
            egui::ScrollArea::vertical().id_salt("word-topics").auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for (i, (name, words)) in TOPICS.iter().enumerate() {
                    if theme::list_row(ui, name, words.len(), 0).clicked() {
                        self.lesson.open_topic(i);
                    }
                }
            });
            return;
        };
        let (name, words) = TOPICS[t];
        let now = fx.word_on.then(|| self.lesson.order.get(self.lesson.at).copied()).flatten();
        let mut step = 0;
        let mut show = false;
        let mut redraw = false;
        ui.horizontal(|ui| {
            if ui.small_button("‹ Topics").clicked() {
                self.lesson.topic = None;
                fx.clear_word();
            }
            ui.label(egui::RichText::new(name).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Mix").on_hover_text("Next goes through the words in a random order").clicked() {
                    let mut seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.subsec_nanos()) | 1;
                    for i in (1..self.lesson.order.len()).rev() {
                        seed ^= seed << 13;
                        seed ^= seed >> 17;
                        seed ^= seed << 5;
                        self.lesson.order.swap(i, seed as usize % (i + 1));
                    }
                    self.lesson.at = 0;
                    self.lesson.go();
                }
            });
        });
        if self.lesson.topic.is_none() {
            return;
        }
        ui.add_space(4.0);
        // Next is what is clicked all the time: the big one.
        ui.horizontal(|ui| {
            let h = 38.0;
            let gap = ui.spacing().item_spacing.x;
            let covered = now.is_some() && self.lesson.shown() != Hint::Word;
            let rest = ui.available_width() - 80.0 - gap;
            if ui.add_enabled(now.is_some(), egui::Button::new("‹ Back").min_size(egui::vec2(80.0, h))).clicked() {
                step = -1;
            }
            let big = |t: &str, on: bool| {
                let b = egui::Button::new(egui::RichText::new(t).strong().size(15.0));
                if on { b.fill(theme::accent_dim()) } else { b }
            };
            if covered {
                let w = (rest - gap) / 2.0;
                show = ui.add_sized([w, h], big("Show the word", true)).on_hover_text("Space").clicked();
                if ui.add_sized([w, h], big("Next ›", false)).on_hover_text("Right arrow").clicked() {
                    step = 1;
                }
            } else {
                let label = match now {
                    Some(_) => format!("Next ›   {} / {}", self.lesson.at + 1, words.len()),
                    None => "Start".into(),
                };
                if ui.add_sized([rest, h], big(&label, true)).on_hover_text("Right arrow").clicked() {
                    step = 1;
                }
            }
        });
        ui.add_space(2.0);
        ui.horizontal_wrapped(|ui| {
            for (h, l, tip) in [
                (Hint::Word, "Word", "The word is there right away"),
                (Hint::First, "First letter", "Only the first letter, until you show the word"),
                (Hint::Hidden, "Quiz", "A question mark, until you show the word"),
            ] {
                if ui.selectable_label(self.lesson.hint == h, l).on_hover_text(tip).clicked() {
                    self.lesson.hint = h;
                    self.lesson.open = false;
                    redraw = true;
                }
            }
            ui.separator();
            redraw |= ui.checkbox(&mut self.lesson.zh, "中文").on_hover_text("The Chinese word under the English one").changed();
            redraw |= ui.checkbox(&mut self.lesson.right, "Right side").on_hover_text("The picture and the word on the right of the picture").changed();
        });
        // Keys, unless something is being typed or an open video uses them.
        if !ui.ctx().wants_keyboard_input() && !fx.clip && now.is_some() {
            ui.input(|i| {
                if i.key_pressed(egui::Key::ArrowRight) {
                    step = 1;
                } else if i.key_pressed(egui::Key::ArrowLeft) {
                    step = -1;
                } else if i.key_pressed(egui::Key::Space) {
                    show = true;
                }
            });
        }
        if step != 0 {
            if now.is_some() {
                self.lesson.step(step);
            } else {
                self.lesson.go();
            }
        } else if show && now.is_some() {
            self.lesson.open = true;
            redraw = true;
        }
        if redraw {
            self.redraw_word(fx);
        }
        ui.add_space(4.0);
        egui::ScrollArea::vertical().id_salt(("words", t)).auto_shrink([false, false]).show(ui, |ui| {
            let gap = 8.0;
            let avail = ui.available_width();
            let cols = ((avail + gap) / (84.0 + gap)).floor().max(2.0) as usize;
            let tile = (avail - gap * (cols as f32 - 1.0)) / cols as f32;
            ui.spacing_mut().item_spacing = egui::vec2(gap, gap);
            for (r, row) in words.chunks(cols).enumerate() {
                ui.horizontal(|ui| {
                    for (c, word) in row.iter().enumerate() {
                        let i = r * cols + c;
                        let thumb = match word.show {
                            P(key) => self.lib.item(key).and_then(|it| self.thumbs.get(&it).map(|t| (t.id(), t.size_vec2()))),
                            A(_) => None,
                        };
                        let icon = if matches!(word.show, A(_)) { theme::ChipIcon::Sparkle } else { theme::ChipIcon::Picture };
                        if theme::word_tile(ui, tile, thumb, icon, word.en, now == Some(i)).clicked() {
                            if now == Some(i) {
                                fx.clear_word();
                            } else {
                                self.lesson.at = self.lesson.order.iter().position(|&o| o == i).unwrap_or(0);
                                self.lesson.go();
                            }
                        }
                    }
                });
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hints() {
        assert_eq!(hinted("lion", Hint::First), "l _ _ _");
        assert_eq!(hinted("hot dog", Hint::First), "h _ _   d _ _");
        assert_eq!(hinted("yo-yo", Hint::First), "y _- _ _");
        assert_eq!(hinted("lion", Hint::Hidden), "?");
        assert_eq!(hinted("ice cream", Hint::Word), "ice cream");
    }

    #[test]
    fn next_and_back_go_round() {
        let mut l = Lesson { hint: Hint::Hidden, ..Default::default() };
        assert!(l.word().is_none());
        l.open_topic(0);
        assert_eq!(l.word().unwrap().en, "dog");
        l.open = true;
        l.step(-1);
        assert_eq!(l.word().unwrap().en, TOPICS[0].1.last().unwrap().en);
        assert!(!l.open && l.due, "a new word starts hidden");
        l.step(1);
        assert_eq!(l.word().unwrap().en, "dog");
    }
}
