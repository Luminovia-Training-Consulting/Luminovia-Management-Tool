import { readdirSync, readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { describe, expect, it } from 'vitest'

function chunkRegex(name: string): RegExp {
  const source = readFileSync(resolve('nuxt.config.ts'), 'utf8')
  const marker = `name: '${name}'`
  const start = source.indexOf(marker)
  if (start === -1) throw new Error(`Missing codeSplitting group: ${name}`)
  const snippet = source.slice(start, start + 1200)
  const match = /test:\s*\/(.+)\/,\s*\n/.exec(snippet)
  if (!match?.[1]) throw new Error(`Missing test regex for codeSplitting group: ${name}`)
  return new RegExp(match[1])
}

describe('nuxt.config.ts chunk boundaries', () => {
  const lazyCourses = chunkRegex('lazy-courses')
  const lazyLms = chunkRegex('lazy-lms')

  it('excludes all LMS, H5P, SCORM, LTI, Grade, Quiz, Studio, Room, QuestionBank, Assignment, Submission, Exam, Enrolment, and Withdrawal SFCs from lazy-courses', () => {
    const dirs = ['app/components/organisms', 'app/components/templates']
    const excludedPrefixes = [
      'CourseH5p',
      'CourseScorm',
      'CourseLti',
      'CourseQuestionBank',
      'CourseGrade',
      'CourseQuiz',
      'CourseStudio',
      'CourseRoom',
      'CourseExams',
      'CourseTimedExam',
      'CourseTextExam',
      'CourseEnrolment',
      'CourseWithdrawal',
      'CourseAssignment',
      'CourseSubmission',
      'ExamGradeImportModal',
    ]
    const lmsInCourses: string[] = []
    for (const dir of dirs) {
      for (const file of readdirSync(resolve(dir))) {
        if (!file.endsWith('.vue')) continue
        if (!excludedPrefixes.some((prefix) => file.startsWith(prefix))) continue
        const normalized = `frontend/${dir}/${file}`
        if (lazyCourses.test(normalized)) lmsInCourses.push(normalized)
      }
    }
    expect(lmsInCourses).toEqual([])
  })

  it('places CourseRoom* and ExamGradeImportModal in lazy-lms while excluding AcademyPublicLinks', () => {
    expect(lazyLms.test('frontend/app/components/templates/CourseRoom.vue')).toBe(true)
    expect(lazyLms.test('frontend/app/components/templates/CourseRoomMaterials.vue')).toBe(true)
    expect(lazyLms.test('frontend/app/components/templates/CourseRoomTeaching.vue')).toBe(true)
    expect(lazyLms.test('frontend/app/components/organisms/ExamGradeImportModal.vue')).toBe(true)
    expect(lazyLms.test('frontend/app/components/templates/AcademyPublicLinks.vue')).toBe(false)
    expect(lazyLms.test('frontend/app/components/templates/AcademyAccess.vue')).toBe(true)
  })

  it('keeps non-LMS course overview SFCs inside lazy-courses', () => {
    expect(lazyCourses.test('frontend/app/components/templates/CoursesDirectory.vue')).toBe(true)
    expect(lazyCourses.test('frontend/app/components/templates/CourseWorkspace.vue')).toBe(true)
    expect(lazyCourses.test('frontend/app/components/organisms/CourseDirectoryCard.vue')).toBe(true)
    expect(lazyCourses.test('frontend/app/components/organisms/OverviewUpcomingCoursesCard.vue')).toBe(false)
  })
})
