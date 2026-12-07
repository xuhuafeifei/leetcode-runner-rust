//! The GraphQL documents the plugin sends. Names and shapes follow the
//! LeetCode web client so the responses keep working across site versions.

pub const USER_STATUS: &str = r#"
query globalData {
  userStatus {
    isSignedIn
    isPremium
    username
    realName
    userSlug
  }
}
"#;

pub const QUESTION_DATA: &str = r#"
query questionData($titleSlug: String!) {
  question(titleSlug: $titleSlug) {
    questionId
    questionFrontendId
    title
    titleSlug
    content
    translatedTitle
    translatedContent
    isPaidOnly
    difficulty
    status
    sampleTestCase
    exampleTestcases
    metaData
    topicTags {
      name
      translatedName
      slug
    }
    codeSnippets {
      lang
      langSlug
      code
    }
  }
}
"#;

pub const PROBLEM_SET: &str = r#"
query problemsetQuestionList($categorySlug: String, $limit: Int, $skip: Int, $filters: QuestionListFilterInput) {
  problemsetQuestionList(
    categorySlug: $categorySlug
    limit: $limit
    skip: $skip
    filters: $filters
  ) {
    hasMore
    total
    questions {
      acRate
      difficulty
      frontendQuestionId
      paidOnly
      status
      title
      titleCn
      titleSlug
      topicTags {
        name
        nameTranslated
        slug
      }
    }
  }
}
"#;

/// leetcode.cn — `todayRecord` is an array.
pub const QUESTION_OF_TODAY_CN: &str = r#"
query questionOfToday {
  todayRecord {
    date
    userStatus
    question {
      questionId
      frontendQuestionId: questionFrontendId
      difficulty
      title
      titleCn: translatedTitle
      titleSlug
      paidOnly: isPaidOnly
      acRate
      status
    }
  }
}
"#;

/// leetcode.com — single `activeDailyCodingChallengeQuestion`.
pub const QUESTION_OF_TODAY_COM: &str = r#"
query questionOfToday {
  activeDailyCodingChallengeQuestion {
    date
    userStatus
    question {
      questionId
      frontendQuestionId: questionFrontendId
      difficulty
      title
      titleSlug
      paidOnly: isPaidOnly
      acRate
      status
    }
  }
}
"#;

pub const RANDOM_QUESTION: &str = r#"
query randomQuestion($categorySlug: String, $filters: QuestionListFilterInput) {
  randomQuestion(categorySlug: $categorySlug, filters: $filters) {
    questionId
    title
    titleSlug
    difficulty
    status
    paidOnly
  }
}
"#;

/// Month grid of daily challenges — leetcode.com.
pub const DAILY_MONTH_COM: &str = r#"
query dailyCodingQuestionRecords($year: Int!, $month: Int!) {
  dailyCodingChallengeV2(year: $year, month: $month) {
    challenges {
      date
      userStatus
      question {
        frontendQuestionId: questionFrontendId
        title
        titleCn: translatedTitle
        titleSlug
        difficulty
      }
    }
  }
}
"#;

/// Month grid of daily challenges — leetcode.cn (`dailyQuestionRecords` is a flat list).
pub const DAILY_MONTH_CN: &str = r#"
query dailyQuestionRecords($year: Int!, $month: Int!) {
  dailyQuestionRecords(year: $year, month: $month) {
    date
    userStatus
    question {
      frontendQuestionId: questionFrontendId
      title
      titleCn: translatedTitle
      titleSlug
      difficulty
    }
  }
}
"#;

pub const SUBMISSION_LIST: &str = r#"
query submissionList($offset: Int!, $limit: Int!, $lastKey: String, $questionSlug: String!) {
  submissionList(
    offset: $offset
    limit: $limit
    lastKey: $lastKey
    questionSlug: $questionSlug
  ) {
    lastKey
    hasNext
    submissions {
      id
      status
      statusDisplay
      lang
      runtime
      memory
      timestamp
      isPending
    }
  }
}
"#;

/// leetcode.com — plural field, numeric id, lang object.
pub const SUBMISSION_DETAIL_COM: &str = r#"
query submissionDetails($submissionId: Int!) {
  submissionDetails(submissionId: $submissionId) {
    code
    runtime
    memory
    statusCode
    lang {
      name
      verboseName
    }
  }
}
"#;

/// leetcode.cn — singular field, ID! id, scalar lang.
pub const SUBMISSION_DETAIL_CN: &str = r#"
query submissionDetails($submissionId: ID!) {
  submissionDetail(submissionId: $submissionId) {
    code
    runtime
    memory
    statusDisplay
    lang
    langVerboseName
  }
}
"#;

pub const SOLUTION_LIST: &str = r#"
query questionTopicsList($questionSlug: String!, $skip: Int, $first: Int) {
  questionSolutionArticles(questionSlug: $questionSlug, skip: $skip, first: $first) {
    totalNum
    edges {
      node {
        slug
        title
        upvoteCount
        author {
          username
          profile {
            realName
          }
        }
        tags {
          name
          nameTranslated
          slug
          tagType
        }
      }
    }
  }
}
"#;

pub const SOLUTION_ARTICLE: &str = r#"
query discussTopic($slug: String) {
  solutionArticle(slug: $slug, orderBy: DEFAULT) {
    slug
    title
    content
    author {
      username
      profile {
        realName
      }
    }
    tags {
      name
      nameTranslated
      slug
      tagType
    }
  }
}
"#;

pub const SOLUTION_LIST_COM: &str = r#"
query questionTopicsList($questionSlug: String!, $skip: Int, $first: Int) {
  ugcArticleSolutionArticles(questionSlug: $questionSlug, skip: $skip, first: $first) {
    totalNum
    edges {
      node {
        slug
        title
        upvoteCount
        author {
          username
          profile {
            realName
          }
        }
        topicTags {
          name
          slug
        }
      }
    }
  }
}
"#;

pub const SOLUTION_ARTICLE_COM: &str = r#"
query discussTopic($slug: String) {
  ugcArticleSolutionArticle(slug: $slug) {
    slug
    title
    content
    author {
      username
      profile {
        realName
      }
    }
    topicTags {
      name
      slug
    }
  }
}
"#;
