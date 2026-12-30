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
        w("wolf", "狼", P("Animals/Wolf.webp")), w("fox", "狐狸", P("Animals/Fox.webp")), w("bear", "熊", P("Animals/Bear.webp")), w("panda", "熊猫", P("Animals/Panda.webp")),
        w("tiger", "老虎", P("Animals/Tiger.webp")), w("deer", "鹿", P("Animals/Deer.png")), w("koala", "考拉", P("Animals/Koala.png")), w("donkey", "驴", P("Animals/Donkey.webp")),
        w("goose", "鹅", P("Animals/Goose.webp")), w("swan", "天鹅", P("Animals/Swan.png")), w("turkey", "火鸡", P("Animals/Turkey.png")), w("polar bear", "北极熊", P("Animals/Polar bear.png")),
        w("leopard", "豹子", P("Animals/Leopard.png")), w("seal", "海豹", P("Animals/Seal.webp")), w("jellyfish", "水母", P("Animals/Jellyfish.webp")), w("squid", "鱿鱼", P("Animals/Squid.png")),
        w("lobster", "龙虾", P("Animals/Lobster.webp")), w("ant", "蚂蚁", P("Animals/Ant.webp")), w("ladybug", "瓢虫", P("Animals/Ladybug.webp")), w("worm", "虫子", P("Animals/Worm.png")),
        w("lizard", "蜥蜴", P("Animals/Lizard.webp")), w("mosquito", "蚊子", P("Animals/Mosquito.webp")),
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
    ("Fruit", &[
        w("apple", "苹果", P("Fruit/Apple.webp")), w("banana", "香蕉", P("Fruit/Banana.png")), w("orange", "橙子", P("Fruit/Orange.webp")), w("pear", "梨", P("Fruit/Pear.webp")),
        w("grapes", "葡萄", P("Fruit/Grapes.webp")), w("strawberry", "草莓", P("Fruit/Strawberry.webp")), w("cherries", "樱桃", P("Fruit/Cherries.webp")), w("lemon", "柠檬", P("Fruit/Lemon.webp")),
        w("lime", "青柠", P("Fruit/Lime.png")), w("pineapple", "菠萝", P("Fruit/Pineapple.webp")), w("watermelon", "西瓜", P("Fruit/Watermelon.webp")), w("melon", "甜瓜", P("Fruit/Melon.webp")),
        w("peach", "桃子", P("Fruit/Peach.png")), w("mango", "芒果", P("Fruit/Mango.webp")), w("kiwi", "猕猴桃", P("Fruit/Kiwi.webp")), w("plum", "李子", P("Fruit/Plum.png")),
        w("coconut", "椰子", P("Fruit/Coconut.png")), w("blueberries", "蓝莓", P("Fruit/Blueberries.webp")), w("raspberry", "树莓", P("Fruit/Raspberry.png")), w("dragon fruit", "火龙果", P("Fruit/Dragon fruit.png")),
        w("lychee", "荔枝", P("Fruit/Lychee.png")), w("pomegranate", "石榴", P("Fruit/Pomegranate.png")), w("avocado", "牛油果", P("Fruit/Avocado.webp")),
    ]),
    ("Vegetables", &[
        w("tomato", "西红柿", P("Vegetables/Tomato.png")), w("potato", "土豆", P("Vegetables/Potato.webp")), w("carrot", "胡萝卜", P("Vegetables/Carrot.webp")), w("corn", "玉米", P("Vegetables/Corn.webp")),
        w("broccoli", "西兰花", P("Vegetables/Broccoli.webp")), w("cabbage", "卷心菜", P("Vegetables/Cabbage.png")), w("lettuce", "生菜", P("Vegetables/Lettuce.webp")), w("cucumber", "黄瓜", P("Vegetables/Cucumber.webp")),
        w("onion", "洋葱", P("Vegetables/Onion.webp")), w("garlic", "大蒜", P("Vegetables/Garlic.webp")), w("pepper", "青椒", P("Vegetables/Pepper.webp")), w("chili", "辣椒", P("Vegetables/Chili.png")),
        w("eggplant", "茄子", P("Vegetables/Eggplant.png")), w("mushroom", "蘑菇", P("Vegetables/Mushroom.png")), w("peas", "豌豆", P("Vegetables/Peas.webp")), w("beans", "豆子", P("Vegetables/Beans.webp")),
        w("pumpkin", "南瓜", P("Vegetables/Pumpkin.png")), w("cauliflower", "花椰菜", P("Vegetables/Cauliflower.png")), w("radish", "小萝卜", P("Vegetables/Radish.png")), w("celery", "芹菜", P("Vegetables/Celery.png")),
        w("sweet potato", "红薯", P("Vegetables/Sweet potato.png")), w("ginger", "姜", P("Vegetables/Ginger.webp")), w("olives", "橄榄", P("Vegetables/Olives.png")),
    ]),
    ("Food", &[
        w("bread", "面包", P("Food/Bread.png")), w("rice", "米饭", P("Food/Rice.png")), w("noodles", "面条", P("Food/Noodles.webp")), w("soup", "汤", P("Food/Soup.png")),
        w("dumplings", "饺子", P("Food/Dumplings.png")), w("egg", "鸡蛋", P("Food/Egg.png")), w("meat", "肉", P("Food/Meat.png")), w("steak", "牛排", P("Food/Steak.png")),
        w("chicken leg", "鸡腿", P("Food/Chicken leg.webp")), w("sausage", "香肠", P("Food/Sausage.png")), w("bacon", "培根", P("Food/Bacon.webp")), w("shrimp", "虾", P("Food/Shrimp.png")),
        w("sushi", "寿司", P("Food/Sushi.png")), w("cheese", "奶酪", P("Food/Cheese.webp")), w("butter", "黄油", P("Food/Butter.png")), w("salad", "沙拉", P("Food/Salad.webp")),
        w("sandwich", "三明治", P("Food/Sandwich.png")), w("pizza", "披萨", P("Food/Pizza.webp")), w("burger", "汉堡", P("Food/Burger.webp")), w("hot dog", "热狗", P("Food/Hot dog.webp")),
        w("French fries", "薯条", P("Food/French fries.png")), w("spaghetti", "意大利面", P("Food/Spaghetti.png")), w("taco", "墨西哥卷饼", P("Food/Taco.webp")), w("pancakes", "煎饼", P("Food/Pancakes.webp")),
        w("cereal", "麦片", P("Food/Cereal.png")), w("yogurt", "酸奶", P("Food/Yogurt.png")), w("jam", "果酱", P("Food/Jam.png")), w("honey", "蜂蜜", P("Food/Honey.png")),
        w("salt", "盐", P("Food/Salt.webp")),
    ]),
    ("Snacks and drinks", &[
        w("water", "水", P("Food/Water.png")), w("milk", "牛奶", P("Food/Milk.png")), w("juice", "果汁", P("Food/Juice.webp")), w("tea", "茶", P("Food/Tea.webp")),
        w("coffee", "咖啡", P("Food/Coffee.webp")), w("soda", "汽水", P("Food/Soda.png")), w("bubble tea", "珍珠奶茶", P("Food/Bubble tea.webp")), w("cake", "蛋糕", P("Food/Cake.png")),
        w("cupcake", "纸杯蛋糕", P("Food/Cupcake.png")), w("cookie", "饼干", P("Food/Cookie.webp")), w("doughnut", "甜甜圈", P("Food/Doughnut.webp")), w("pie", "馅饼", P("Food/Pie.webp")),
        w("chocolate", "巧克力", P("Food/Chocolate.png")), w("candy", "糖果", P("Food/Candy.png")), w("lollipop", "棒棒糖", P("Food/Lollipop.png")), w("ice cream", "冰淇淋", P("Food/Ice cream.webp")),
        w("popcorn", "爆米花", P("Food/Popcorn.webp")), w("potato chips", "薯片", P("Food/Potato chips.png")), w("peanuts", "花生", P("Food/Peanuts.png")), w("moon cake", "月饼", P("Food/Moon cake.png")),
    ]),
    ("School things", &[
        w("book", "书", P("School things/Book.png")), w("notebook", "笔记本", P("School things/Notebook.png")), w("pencil", "铅笔", P("School things/Pencil.webp")), w("pen", "钢笔", P("School things/Pen.png")),
        w("crayon", "蜡笔", P("School things/Crayon.png")), w("marker", "马克笔", P("School things/Marker.png")), w("eraser", "橡皮", P("School things/Eraser.png")), w("pencil sharpener", "卷笔刀", P("School things/Pencil sharpener.png")),
        w("ruler", "尺子", P("School things/Ruler.png")), w("glue", "胶水", P("School things/Glue.png")), w("scissors", "剪刀", P("School things/Scissors.webp")), w("pencil case", "铅笔盒", P("School things/Pencil case.png")),
        w("backpack", "书包", P("School things/Backpack.png")), w("paper", "纸", P("School things/Paper.png")), w("paint", "颜料", P("School things/Paint.png")), w("paintbrush", "画笔", P("School things/Paintbrush.png")),
        w("desk", "书桌", P("School things/Desk.png")), w("blackboard", "黑板", P("School things/Blackboard.png")), w("whiteboard", "白板", P("School things/Whiteboard.png")), w("computer", "电脑", P("School things/Computer.png")),
        w("calculator", "计算器", P("School things/Calculator.png")), w("globe", "地球仪", P("School things/Globe.png")), w("calendar", "日历", P("School things/Calendar.png")), w("homework", "作业", P("School things/Homework.png")),
        w("microscope", "显微镜", P("School things/Microscope.png")), w("magnifying glass", "放大镜", P("School things/Magnifying glass.webp")), w("school", "学校", P("School things/School.png")),
    ]),
    ("Rooms", &[
        w("house", "房子", P("Rooms/House (inside).png")), w("kitchen", "厨房", P("Rooms/Kitchen.png")), w("bathroom", "浴室", P("Rooms/Bathroom.png")), w("bedroom", "卧室", P("Rooms/Bedroom.png")),
        w("living room", "客厅", P("Rooms/Living room.png")), w("dining room", "餐厅", P("Rooms/Dining room.png")), w("garden", "花园", P("Rooms/Garden.png")), w("garage", "车库", P("Rooms/Garage.png")),
        w("classroom", "教室", P("Rooms/Classroom.png")), w("library", "图书馆", P("Rooms/Library.png")), w("office", "办公室", P("Rooms/Office.png")),
    ]),
    ("At home", &[
        w("bed", "床", P("Home/Bed.png")), w("sofa", "沙发", P("Home/Sofa.png")), w("chair", "椅子", P("Home/Chair.png")), w("table", "桌子", P("Home/Table.png")),
        w("lamp", "台灯", P("Home/Lamp.png")), w("door", "门", P("Home/Door.png")), w("window", "窗户", P("Home/Window.png")), w("clock", "钟", P("Home/Clock.png")),
        w("bookshelf", "书架", P("Home/Bookshelf.png")), w("wardrobe", "衣柜", P("Home/Wardrobe.png")), w("rug", "地毯", P("Home/Rug.png")), w("pillow", "枕头", P("Home/Pillow.png")),
        w("television", "电视", P("Things and places/Television.webp")), w("phone", "手机", P("Home/Phone.png")), w("fridge", "冰箱", P("Home/Fridge.png")), w("oven", "烤箱", P("Home/Oven.png")),
        w("microwave", "微波炉", P("Home/Microwave.png")), w("washing machine", "洗衣机", P("Home/Washing machine.png")), w("sink", "水槽", P("Home/Sink.png")), w("bathtub", "浴缸", P("Home/Bathtub.png")),
        w("shower", "淋浴", P("Home/Shower.png")), w("toilet", "马桶", P("Home/Toilet.png")), w("mirror", "镜子", P("Home/Mirror.png")), w("towel", "毛巾", P("Home/Towel.png")),
        w("soap", "肥皂", P("Home/Soap.png")), w("toothbrush", "牙刷", P("Home/Toothbrush.png")), w("toothpaste", "牙膏", P("Home/Toothpaste.png")), w("plate", "盘子", P("Home/Plate.webp")),
        w("cup", "杯子", P("Home/Cup.webp")), w("spoon", "勺子", P("Home/Spoon.png")), w("fork and knife", "刀叉", P("Home/Fork and knife.png")), w("chopsticks", "筷子", P("Home/Chopsticks.webp")),
        w("pan", "平底锅", P("Home/Pan.png")), w("key", "钥匙", P("Home/Key.png")), w("plant", "植物", P("Home/Plant.png")), w("broom", "扫帚", P("Home/Broom.webp")),
        w("trash can", "垃圾桶", P("Home/Trash can.webp")),
    ]),
    ("Clothes", &[
        w("T-shirt", "T恤", P("Clothes/T-shirt.png")), w("sweater", "毛衣", P("Clothes/Sweater.png")), w("jacket", "夹克", P("Clothes/Jacket.png")), w("coat", "大衣", P("Clothes/Coat.png")),
        w("pants", "裤子", P("Clothes/Pants.png")), w("shorts", "短裤", P("Clothes/Shorts.png")), w("skirt", "裙子", P("Clothes/Skirt.png")), w("dress", "连衣裙", P("Clothes/Dress.png")),
        w("socks", "袜子", P("Clothes/Socks.webp")), w("shoes", "鞋子", P("Clothes/Shoes.png")), w("sneakers", "运动鞋", P("Clothes/Sneakers.png")), w("boots", "靴子", P("Clothes/Boots.png")),
        w("sandals", "凉鞋", P("Clothes/Sandals.png")), w("hat", "帽子", P("Clothes/Hat.png")), w("cap", "鸭舌帽", P("Clothes/Cap.png")), w("scarf", "围巾", P("Clothes/Scarf.png")),
        w("gloves", "手套", P("Clothes/Gloves.png")), w("belt", "腰带", P("Clothes/Belt.png")), w("tie", "领带", P("Clothes/Tie.png")), w("glasses", "眼镜", P("Clothes/Glasses.png")),
        w("sunglasses", "太阳镜", P("Clothes/Sunglasses.png")), w("watch", "手表", P("Clothes/Watch.png")), w("ring", "戒指", P("Clothes/Ring.webp")), w("pajamas", "睡衣", P("Clothes/Pajamas.png")),
        w("swimsuit", "泳衣", P("Clothes/Swimsuit.png")), w("umbrella", "雨伞", P("Clothes/Umbrella.webp")),
    ]),
    ("Family", &[
        w("mother", "妈妈", P("Family and jobs/Mother.png")), w("father", "爸爸", P("Family and jobs/Father.png")), w("sister", "姐妹", P("Family and jobs/Sister.png")), w("brother", "兄弟", P("Family and jobs/Brother.png")),
        w("baby", "宝宝", P("Family and jobs/Baby.png")), w("grandma", "奶奶", P("Family and jobs/Grandma.png")), w("grandpa", "爷爷", P("Family and jobs/Grandpa.png")), w("aunt", "阿姨", P("Family and jobs/Aunt.png")),
        w("uncle", "叔叔", P("Family and jobs/Uncle.png")),
    ]),
    ("Jobs", &[
        w("teacher", "老师", P("Family and jobs/Teacher.png")), w("doctor", "医生", P("Family and jobs/Doctor.png")), w("nurse", "护士", P("Family and jobs/Nurse.png")), w("police officer", "警察", P("Family and jobs/Police officer.png")),
        w("firefighter", "消防员", P("Family and jobs/Firefighter.png")), w("farmer", "农民", P("Family and jobs/Farmer.png")), w("cook", "厨师", P("Family and jobs/Cook.png")), w("pilot", "飞行员", P("Family and jobs/Pilot.png")),
        w("scientist", "科学家", P("Family and jobs/Scientist.png")), w("artist", "画家", P("Family and jobs/Artist.png")), w("singer", "歌手", P("Family and jobs/Singer.png")), w("astronaut", "宇航员", P("Family and jobs/Astronaut.png")),
        w("builder", "建筑工人", P("Family and jobs/Builder.png")), w("mechanic", "修理工", P("Family and jobs/Mechanic.png")), w("judge", "法官", P("Family and jobs/Judge.png")), w("student", "学生", P("Family and jobs/Student.png")),
        w("king", "国王", P("Family and jobs/King.png")), w("princess", "公主", P("Family and jobs/Princess.png")), w("superhero", "超级英雄", P("Family and jobs/Superhero.png")), w("ninja", "忍者", P("Family and jobs/Ninja.png")),
    ]),
    ("Actions", &[
        w("run", "跑", P("Actions/Run.png")), w("walk", "走", P("Actions/Walk.png")), w("swim", "游泳", P("Actions/Swim.png")), w("dance", "跳舞", P("Actions/Dance.png")),
        w("climb", "爬", P("Actions/Climb.png")), w("ride a bike", "骑自行车", P("Actions/Ride a bike.png")), w("ski", "滑雪", P("Actions/Ski.png")), w("surf", "冲浪", P("Actions/Surf.png")),
        w("read a book", "看书", P("Actions/Read a book.png")), w("write", "写", P("Actions/Write.png")), w("sing", "唱歌", P("Actions/Sing.png")), w("paint a picture", "画画", P("Actions/Paint a picture.png")),
        w("cook dinner", "做晚饭", P("Actions/Cook dinner.png")), w("eat", "吃", P("Actions/Eat.png")), w("drink", "喝", P("Actions/Drink.png")), w("sleep", "睡觉", P("Actions/Sleep.png")),
        w("wake up", "醒来", P("Actions/Wake up.png")), w("brush your teeth", "刷牙", P("Actions/Brush your teeth.png")), w("wash your hands", "洗手", P("Actions/Wash your hands.png")), w("take a bath", "洗澡", P("Actions/Take a bath.png")),
        w("watch TV", "看电视", P("Actions/Watch TV.png")), w("listen to music", "听音乐", P("Actions/Listen to music.png")), w("use a computer", "用电脑", P("Actions/Use a computer.png")), w("raise your hand", "举手", P("Actions/Raise your hand.png")),
    ]),
    ("Colors", &[
        w("red", "红色", P("Colors and shapes/Red.png")), w("orange", "橙色", P("Colors and shapes/Orange color.png")), w("yellow", "黄色", P("Colors and shapes/Yellow.png")), w("green", "绿色", P("Colors and shapes/Green.png")),
        w("blue", "蓝色", P("Colors and shapes/Blue.png")), w("purple", "紫色", P("Colors and shapes/Purple.png")), w("pink", "粉色", P("Colors and shapes/Pink.png")), w("brown", "棕色", P("Colors and shapes/Brown.png")),
        w("black", "黑色", P("Colors and shapes/Black.png")), w("white", "白色", P("Colors and shapes/White.png")), w("gray", "灰色", P("Colors and shapes/Gray.png")), w("gold", "金色", P("Colors and shapes/Gold.png")),
    ]),
    ("Shapes", &[
        w("circle", "圆形", P("Colors and shapes/Circle.png")), w("square", "正方形", P("Colors and shapes/Square.png")), w("triangle", "三角形", P("Colors and shapes/Triangle.png")), w("rectangle", "长方形", P("Colors and shapes/Rectangle.png")),
        w("star", "星形", P("Colors and shapes/Star shape.png")), w("heart", "心形", P("Colors and shapes/Heart shape.png")), w("oval", "椭圆形", P("Colors and shapes/Oval.png")), w("diamond", "菱形", P("Colors and shapes/Diamond.png")),
        w("pentagon", "五边形", P("Colors and shapes/Pentagon.png")), w("hexagon", "六边形", P("Colors and shapes/Hexagon.png")),
    ]),
    ("Transport", &[
        w("car", "汽车", P("Things and places/Car.webp")), w("bus", "公共汽车", P("Things and places/Bus.webp")), w("bicycle", "自行车", P("Things and places/Bicycle.webp")), w("motorcycle", "摩托车", P("Things and places/Motorcycle.webp")),
        w("train", "火车", P("Things and places/Train.png")), w("subway", "地铁", P("Things and places/Subway.png")), w("airplane", "飞机", P("Things and places/Airplane.webp")), w("helicopter", "直升机", P("Things and places/Helicopter.png")),
        w("ship", "轮船", P("Things and places/Ship.png")), w("boat", "帆船", P("Things and places/Boat.webp")), w("taxi", "出租车", P("Things and places/Taxi.webp")), w("truck", "卡车", P("Things and places/Truck.webp")),
        w("van", "面包车", P("Things and places/Van.png")), w("police car", "警车", P("Things and places/Police car.png")), w("fire engine", "消防车", P("Things and places/Fire engine.png")), w("ambulance", "救护车", P("Things and places/Ambulance.png")),
        w("tractor", "拖拉机", P("Things and places/Tractor.png")), w("racing car", "赛车", P("Things and places/Racing car.png")), w("scooter", "滑板车", P("Things and places/Scooter.png")), w("skateboard", "滑板", P("Things and places/Skateboard.webp")),
        w("rocket", "火箭", P("Hands and stickers/Rocket.webp")), w("UFO", "飞碟", P("Things and places/UFO.webp")),
    ]),
    ("Toys, music and sport", &[
        w("teddy bear", "泰迪熊", P("Things and places/Teddy bear.png")), w("robot", "机器人", P("Things and places/Robot.png")), w("puzzle", "拼图", P("Things and places/Puzzle.png")), w("kite", "风筝", P("Things and places/Kite.png")),
        w("yo-yo", "悠悠球", P("Things and places/Yo-yo.png")), w("dice", "骰子", P("Things and places/Dice.webp")), w("video game", "电子游戏", P("Things and places/Video game.png")), w("balloon", "气球", P("Hands and stickers/Balloon.webp")),
        w("present", "礼物", P("Things and places/Present.webp")), w("football", "足球", P("Things and places/Football.webp")), w("basketball", "篮球", P("Things and places/Basketball.webp")), w("baseball", "棒球", P("Things and places/Baseball.webp")),
        w("volleyball", "排球", P("Things and places/Volleyball.png")), w("tennis", "网球", P("Things and places/Tennis.webp")), w("table tennis", "乒乓球", P("Things and places/Table tennis.webp")), w("badminton", "羽毛球", P("Things and places/Badminton.webp")),
        w("guitar", "吉他", P("Things and places/Guitar.webp")), w("violin", "小提琴", P("Things and places/Violin.webp")), w("piano", "钢琴", P("Things and places/Piano.png")), w("drum", "鼓", P("Things and places/Drum.webp")),
        w("trumpet", "小号", P("Things and places/Trumpet.webp")), w("microphone", "麦克风", P("Things and places/Microphone.png")),
    ]),
    ("Places in town", &[
        w("house", "房子", P("Things and places/House.webp")), w("school", "学校", P("School things/School.png")), w("hospital", "医院", P("Things and places/Hospital.png")), w("shop", "商店", P("Things and places/Shop.png")),
        w("bank", "银行", P("Things and places/Bank.png")), w("post office", "邮局", P("Things and places/Post office.png")), w("museum", "博物馆", P("Things and places/Museum.png")), w("cinema", "电影院", P("Things and places/Cinema.png")),
        w("hotel", "酒店", P("Things and places/Hotel.png")), w("church", "教堂", P("Things and places/Church.png")), w("factory", "工厂", P("Things and places/Factory.png")), w("castle", "城堡", P("Things and places/Castle.png")),
        w("playground", "游乐场", P("Things and places/Playground.png")), w("stadium", "体育场", P("Things and places/Stadium.png")), w("bridge", "桥", P("Things and places/Bridge.png")), w("city", "城市", P("Things and places/City.png")),
    ]),
    ("Nature and space", &[
        w("sun", "太阳", P("Things and places/Sun.png")), w("moon", "月亮", P("Things and places/Moon.png")), w("star", "星星", P("Hands and stickers/Star.webp")), w("Earth", "地球", P("Hands and stickers/Earth.webp")),
        w("planet", "行星", P("Things and places/Planet.webp")), w("cloud", "云", P("Things and places/Cloud.webp")), w("rainbow", "彩虹", P("Things and places/Rainbow.png")), w("snowflake", "雪花", P("Things and places/Snowflake.webp")),
        w("lightning", "闪电", P("Things and places/Lightning.webp")), w("tornado", "龙卷风", P("Things and places/Tornado.webp")), w("fire", "火", P("Things and places/Fire.webp")), w("tree", "树", P("Things and places/Tree.png")),
        w("flower", "花", P("Things and places/Flower.png")), w("rose", "玫瑰", P("Things and places/Rose.png")), w("leaf", "叶子", P("Things and places/Leaf.png")), w("cactus", "仙人掌", P("Things and places/Cactus.webp")),
        w("rock", "石头", P("Things and places/Rock.webp")), w("mountain", "山", P("Things and places/Mountain.png")), w("volcano", "火山", P("Things and places/Volcano.webp")), w("beach", "海滩", P("Things and places/Beach.png")),
        w("island", "岛", P("Things and places/Island.png")), w("desert", "沙漠", P("Things and places/Desert.png")),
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
    let thing = |k: &str| ["Animals/", "Fruit/", "Vegetables/", "Food/", "School things/", "Home/", "Clothes/", "Things and places/"].iter().any(|c| k.starts_with(c));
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
