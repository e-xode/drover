package net.e_xode.drover

private const val COMMON =
  "le la les un une des de du je tu il elle on nous vous mais ma mon me et est à au en c'est ça qui que pas plus oui non merci bon alors donc très bien"

private class Rules(val alike: String, val leastConfidence: Double, val steadyReads: Int)

private val KEYWORDS = mapOf(
  "majordome" to Rules("major majorité majeur maman maison dors adore d'abord jolie homme bonhomme", 0.8, 10),
  "ok majordome" to Rules("major majorité majeur maman maison dors adore d'abord jolie homme bonhomme", 0.5, 6),
  "ok capitaine" to Rules("capitale capital cap copine peine quinzaine habite occupe", 0.5, 6)
)

private val WORD = Regex("\"conf\"\\s*:\\s*([0-9.]+)[^}]*?\"word\"\\s*:\\s*\"([^\"]*)\"")
private val PARTIAL = Regex("\"partial\"\\s*:\\s*\"([^\"]*)\"")

internal class KeywordJudge(keyword: String) {
  private val phrase = keyword.lowercase()
  private val rules = requireNotNull(KEYWORDS[phrase]) { "unknown keyword" }
  private val wanted = phrase.split(" ")
  private var last = ""
  private var steady = 0

  fun grammar(): String =
    (listOf(phrase) + wanted + decoys() + "[unk]").distinct().joinToString(",", "[", "]") { "\"$it\"" }

  private fun decoys(): List<String> = "$COMMON ${rules.alike}".split(" ")

  fun settled(result: String): Boolean {
    steady = 0
    last = ""
    val words = WORD.findAll(result).map { it.groupValues[2] to (it.groupValues[1].toDoubleOrNull() ?: 0.0) }.toList()
    val end = endOf(words)
    return end.map { it.first } == wanted && end.all { it.second >= rules.leastConfidence }
  }

  fun soFar(partial: String): Boolean {
    val text = PARTIAL.find(partial)?.groupValues?.get(1).orEmpty()
    steady = if (text == last) steady + 1 else 0
    last = text
    return steady >= rules.steadyReads && endOf(text.split(" ")) == wanted
  }

  private fun <T> endOf(heard: List<T>): List<T> =
    if (wanted.size == 1 && heard.size != 1) emptyList() else heard.takeLast(wanted.size)
}
