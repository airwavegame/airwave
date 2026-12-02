fn bitflag_get(flags: u8, idx: u8) -> bool {
  let idx = idx & 7;
  (flags >> idx) & 1 != 0
}

fn bitflag_set(flags: u8, idx: u8, val: bool) -> u8 {
  let idx = idx & 7;
  let mask = 1u8 << idx;
  if val { flags | mask } else { flags & !mask }
}

pub fn parse_numeric(str: impl AsRef<str>) -> String {
  let str = str.as_ref();
  let str = str.replace("-", " ");
  let str = str.replace(",", " ");
  let words = str.split_whitespace().collect::<Vec<_>>();
  let mut rendered = String::new();

  let mut add: u16 = 0;
  let mut mul: u16 = 0;

  let mut units: u8 = 0;
  let mut content = false;
  for word in words.iter() {
    if let Some(numeric) = parse_word(word) {
      let flag_ones = bitflag_get(units, 0);
      let flag_tens = bitflag_get(units, 1);
      let flag_hundreds = bitflag_get(units, 2);
      let flag_thousands = bitflag_get(units, 3);

      let is_zero = (add + mul) == 0;

      let mut reset = || {
        add += core::mem::take(&mut mul);
        rendered.push_str(&add.to_string());
        add = 0;
        units = 0;
        content = false;
      };

      match numeric {
        Numeric::Zero => {
          if !is_zero {
            reset();
          }
          reset();
        }
        Numeric::Primitive(primitive) => {
          if flag_ones {
            reset();
          }

          mul += primitive;
          units = bitflag_set(units, 0, true);
          content = true
        }
        Numeric::Teens(primitive) => {
          if flag_ones || flag_tens {
            reset();
          }

          mul += primitive;
          units = bitflag_set(units, 0, true);
          units = bitflag_set(units, 1, true);
          content = true
        }
        Numeric::Tens(tens) => {
          // "six ninety three" is flight 693: a tens word after a ones word
          // starts a new spoken group ("six" | "ninety three"), it does not
          // add to it (which would wrongly give 963).
          if flag_ones || flag_tens {
            reset();
          }

          mul += tens;
          units = bitflag_set(units, 1, true);
          content = true
        }
        Numeric::Hundreds => {
          if flag_hundreds {
            reset();
          }

          mul *= 100;
          add += core::mem::take(&mut mul);
          units = 0;
          units = bitflag_set(units, 2, true);
          content = true
        }
        Numeric::Thousands => {
          if flag_thousands {
            reset();
          }

          mul *= 1000;
          add += core::mem::take(&mut mul);
          units = 0;
          units = bitflag_set(units, 3, true);
          content = true
        }
      };
    }
  }

  if content {
    add += core::mem::take(&mut mul);
    rendered.push_str(&add.to_string());
  }

  rendered
}

enum Numeric {
  Zero,
  Primitive(u16),
  Teens(u16),
  Tens(u16),
  Hundreds,
  Thousands,
}

fn parse_word(word: impl AsRef<str>) -> Option<Numeric> {
  let word = word.as_ref().to_lowercase();
  let num = if word == "zero" {
    Numeric::Zero
  } else if word == "one" {
    Numeric::Primitive(1)
  } else if word == "two" {
    Numeric::Primitive(2)
  } else if word == "three" {
    Numeric::Primitive(3)
  } else if word == "four" {
    Numeric::Primitive(4)
  } else if word == "five" {
    Numeric::Primitive(5)
  } else if word == "six" {
    Numeric::Primitive(6)
  } else if word == "seven" {
    Numeric::Primitive(7)
  } else if word == "eight" {
    Numeric::Primitive(8)
  } else if word == "nine" {
    Numeric::Primitive(9)
  } else if word == "ten" {
    Numeric::Teens(10)
  } else if word == "eleven" {
    Numeric::Teens(11)
  } else if word == "twelve" {
    Numeric::Teens(12)
  } else if word == "thirteen" {
    Numeric::Teens(13)
  } else if word == "fourteen" {
    Numeric::Teens(14)
  } else if word == "fifteen" {
    Numeric::Teens(15)
  } else if word == "sixteen" {
    Numeric::Teens(16)
  } else if word == "seventeen" {
    Numeric::Teens(17)
  } else if word == "eighteen" {
    Numeric::Teens(18)
  } else if word == "nineteen" {
    Numeric::Teens(19)
  } else if word == "twenty" {
    Numeric::Tens(20)
  } else if word == "thirty" {
    Numeric::Tens(30)
  } else if word == "forty" {
    Numeric::Tens(40)
  } else if word == "fifty" {
    Numeric::Tens(50)
  } else if word == "sixty" {
    Numeric::Tens(60)
  } else if word == "seventy" {
    Numeric::Tens(70)
  } else if word == "eighty" {
    Numeric::Tens(80)
  } else if word == "ninety" {
    Numeric::Tens(90)
  } else if word == "hundred" {
    Numeric::Hundreds
  } else if word == "thousand" {
    Numeric::Thousands
  } else {
    return None;
  };

  Some(num)
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn parse_primitives() {
    assert_eq!(parse_numeric("zero"), "0");
    assert_eq!(parse_numeric("one"), "1");
    assert_eq!(parse_numeric("ten"), "10");
    assert_eq!(parse_numeric("eleven"), "11");
  }

  #[test]
  fn parse_combos() {
    assert_eq!(parse_numeric("six seven"), "67");
    assert_eq!(parse_numeric("one thirteen"), "113");
    assert_eq!(parse_numeric("twelve thirteen"), "1213");
  }

  #[test]
  fn parse_multi_tens() {
    assert_eq!(parse_numeric("nineteen"), "19");
    assert_eq!(parse_numeric("twenty"), "20");
    assert_eq!(parse_numeric("thirty"), "30");
    assert_eq!(parse_numeric("fifty seven"), "57");
    assert_eq!(parse_numeric("twenty one one"), "211");
  }

  #[test]
  fn parse_multi_hundreds() {
    assert_eq!(parse_numeric("one hundred"), "100");
    assert_eq!(parse_numeric("one hundred twenty seven"), "127");
    assert_eq!(parse_numeric("one hundred and twenty seven"), "127");
    assert_eq!(parse_numeric("nineteen hundred"), "1900");
    assert_eq!(parse_numeric("thirty hundred"), "3000");
    assert_eq!(parse_numeric("fifty seven hundred"), "5700");
  }

  #[test]
  fn parse_multi_numbers() {
    assert_eq!(parse_numeric("twenty-seven thirty-four"), "2734");

    assert_eq!(parse_numeric("thirteen thirty-four"), "1334");
    assert_eq!(parse_numeric("thirty-four thirteen"), "3413");

    assert_eq!(parse_numeric("thirteen thirty"), "1330");
    assert_eq!(parse_numeric("thirty thirteen"), "3013");
  }

  #[test]
  fn fuzz() {
    assert_eq!(parse_numeric("one four zero"), "140");
    assert_eq!(parse_numeric("four thousand"), "4000");
    assert_eq!(parse_numeric("two thousand five hundred"), "2500");
    assert_eq!(parse_numeric("twenty five hundred"), "2500");
    assert_eq!(parse_numeric("fourteen thousand"), "14000");
    assert_eq!(parse_numeric("one four thousand"), "14000");
  }

  #[test]
  fn parse_callsign_orders() {
    // 2 digit.
    assert_eq!(parse_numeric("six nine"), "69");
    assert_eq!(parse_numeric("sixty nine"), "69");
    // 3 digit.
    assert_eq!(parse_numeric("six nine three"), "693");
    assert_eq!(parse_numeric("sixty nine three"), "693");
    assert_eq!(parse_numeric("six ninety three"), "693");
    // 4 digit.
    assert_eq!(parse_numeric("six nine three three"), "6933");
    assert_eq!(parse_numeric("sixty nine thirty three"), "6933");
    assert_eq!(parse_numeric("twelve thirty four"), "1234");
    // digit + tens, two groups
    assert_eq!(parse_numeric("two forty seven"), "247");
  }
}
