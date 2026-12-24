# Japanese UI test font

`JapaneseTest.otf` is a subset of [Noto Sans CJK JP Regular 2.004](https://github.com/notofonts/noto-cjk/blob/f8d157532fbfaeda587e826d4cd5b21a49186f7c/Sans/OTF/Japanese/NotoSansCJKjp-Regular.otf),
© 2014–2021 Adobe (http://www.adobe.com/), under the [SIL Open Font License 1.1](OFL.txt).
Only the tests embed it. The application uses system fonts.

To reproduce the subset, download the linked file and run this command in
this directory with fontTools 4.62.1. Include the characters sampled by
`japanese_offset` as well as the UI labels.

```sh
pyftsubset NotoSansCJKjp-Regular.otf \
  --text=' AIに頼む前へ戻す日国回路図基板設定計操作配線部品ネットベタルーアワクヒンを表示3D' \
  --layout-features='' --name-IDs='0,1,2,3,4,5,6,13,14' \
  --output-file=JapaneseTest.otf
```
