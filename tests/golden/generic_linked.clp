link "./lib/boxes.clp" as Boxes

<< Um def genérico de outro arquivo é criado como um do próprio arquivo.
auto number_box = Boxes.Box<number> { Value = 7 }
Boxes.Box<string> text_box = Boxes.Box<string> { Value = "oi", Count = 2 }
Boxes.Box<number> short = { Value = 9 }

post(number_box.Get() + 1)
post(text_box.Get() .: " " .: text_box.Count)
post(short.Get())
